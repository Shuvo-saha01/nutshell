//! HEIC (iPhone photos) and AVIF sources.
//!
//! Decoding HEVC and AV1 images needs codec libraries Nutshell doesn't
//! bundle, so an installed decoder turns the photo into a PNG first:
//! libheif's `heif-dec` (called `heif-convert` before libheif 1.17), or
//! ImageMagick, which reads these formats through libheif too. The PNG is
//! then encoded by the built-in image engine like any other image.
//!
//! The decoders apply the photo's stored rotation themselves, so the
//! intermediate PNG is never rotated again.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::conversion::process::{self, Spec};
use crate::conversion::registry::Tool;
use crate::conversion::{tools, ConvertError, ConvertOptions, Ctx, Produced};

/// Decode `input` into a PNG in a fresh subfolder `name` of the work dir.
pub async fn decode_to_png(ctx: &Ctx, input: &Path, name: &str) -> Result<PathBuf, ConvertError> {
    let set = tools::installed_set(Tool::Heif).ok_or(ConvertError::MissingTool(Tool::Heif))?;
    let program = set[0];
    let dir = ctx.subdir(name)?;
    let out = dir.join("decoded.png");
    ctx.report(None, "Decoding photo");
    let args: Vec<OsString> = match program {
        // ImageMagick: name the coders explicitly, so nothing in a file name
        // can select another one.
        "magick" | "convert" => {
            let coder = if is_avif(input) { "avif" } else { "heic" };
            vec![prefixed(coder, input), prefixed("png", &out)]
        }
        _ => vec![input.as_os_str().to_owned(), out.as_os_str().to_owned()],
    };
    let res = process::run(Spec::new(program).args(args).timeout(Duration::from_secs(180)).cwd(&dir), &ctx.cancel, |_| {}).await?;
    match decoded_file(&dir, &out) {
        Some(p) if res.status.success() || p.exists() => Ok(p),
        _ => {
            let tail = process::tail(&res.stderr);
            let lower = tail.to_lowercase();
            let message = if lower.contains("plugin") || lower.contains("no decoder") || lower.contains("unsupported codec") {
                "The installed HEIF decoder can't read this kind of image. On Linux, install libheif's AV1 and HEVC plugins (libheif-plugin-dav1d, libheif-plugin-libde265)."
            } else {
                "This photo couldn't be decoded. It may be damaged."
            };
            Err(ConvertError::engine(message, format!("{program}: exit={:?} {tail}", res.status.code())))
        }
    }
}

fn prefixed(coder: &str, p: &Path) -> OsString {
    let mut s = OsString::from(format!("{coder}:"));
    s.push(p.as_os_str());
    s
}

fn is_avif(p: &Path) -> bool {
    crate::formats::detect::detect(p).map(|d| d.format == "avif").unwrap_or(false)
}

/// The main image a decoder wrote: the requested name, or, when a file holds
/// several images (bursts) and the decoder numbered them, the first one.
/// Depth maps and other auxiliary images are never picked.
fn decoded_file(dir: &Path, wanted: &Path) -> Option<PathBuf> {
    if wanted.is_file() {
        return Some(wanted.to_path_buf());
    }
    let mut pngs: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")))
        .filter(|p| {
            let n = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
            !(n.contains("depth") || n.contains("aux") || n.contains("urn:") || n.contains("alpha"))
        })
        .collect();
    pngs.sort();
    pngs.into_iter().next()
}

pub async fn convert(ctx: &Ctx, input: &Path, to: &str, opts: &ConvertOptions) -> Result<Vec<Produced>, ConvertError> {
    let png = decode_to_png(ctx, input, "decoded").await?;
    ctx.check()?;
    ctx.report(None, format!("Saving as {}", to.to_uppercase()));
    let out = ctx.work.join(format!("out.{to}"));
    let (out2, to2, q) = (out.clone(), to.to_string(), opts.quality());
    tokio::task::spawn_blocking(move || {
        let d = super::image::decode_with(&png, false)?;
        super::image::encode(&d.image, d.icc.as_deref(), &to2, q, &out2)
    })
    .await
    .map_err(|e| ConvertError::engine("The image converter crashed.", e.to_string()))??;
    Ok(Produced::single(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_main_image() {
        let d = tempfile::tempdir().unwrap();
        let wanted = d.path().join("decoded.png");
        for n in ["decoded-2.png", "decoded-1.png", "decoded-1-depth.png", "notes.txt"] {
            std::fs::write(d.path().join(n), b"x").unwrap();
        }
        assert_eq!(decoded_file(d.path(), &wanted).unwrap().file_name().unwrap(), "decoded-1.png");
        std::fs::write(&wanted, b"x").unwrap();
        assert_eq!(decoded_file(d.path(), &wanted).unwrap(), wanted);
    }

    #[test]
    fn imagemagick_coders_are_explicit() {
        assert_eq!(prefixed("heic", Path::new("/a/b.heic")), OsString::from("heic:/a/b.heic"));
    }
}
