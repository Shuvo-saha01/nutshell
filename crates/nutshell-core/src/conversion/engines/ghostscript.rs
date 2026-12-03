//! Making PDFs smaller with Ghostscript's `pdfwrite` device.
//!
//! The document is rewritten with its pictures downsampled and recompressed,
//! duplicate images stored once and fonts subset. Text and vector drawings
//! stay sharp. Pages are never turned (`AutoRotatePages=/None`).

use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;

use crate::conversion::process::{self, Spec};
use crate::conversion::registry::Tool;
use crate::conversion::{tools, ConvertError, ConvertOptions, Ctx, Level, Produced};

/// Ghostscript arguments for a compression level (without the files).
pub fn level_args(level: Level) -> Vec<&'static str> {
    let mut a = vec![
        "-dSAFER",
        "-dBATCH",
        "-dNOPAUSE",
        "-sDEVICE=pdfwrite",
        "-dCompatibilityLevel=1.5",
        "-dAutoRotatePages=/None",
        "-dDetectDuplicateImages=true",
        "-dCompressFonts=true",
        "-dSubsetFonts=true",
    ];
    match level {
        // 300 dpi pictures
        Level::Light => a.push("-dPDFSETTINGS=/printer"),
        // 150 dpi
        Level::Balanced => a.push("-dPDFSETTINGS=/ebook"),
        // 96 dpi: /screen's 72 dpi makes photos of documents unreadable
        Level::Strong => a.extend([
            "-dPDFSETTINGS=/screen",
            "-dColorImageResolution=96",
            "-dGrayImageResolution=96",
            "-dMonoImageResolution=300",
        ]),
    }
    a
}

pub async fn compress(ctx: &Ctx, input: &Path, opts: &ConvertOptions) -> Result<Vec<Produced>, ConvertError> {
    let out = ctx.work.join("out.pdf");
    if let Some(target) = opts.target_size {
        compress_to_size(ctx, input, target, &out).await?;
        return Ok(Produced::single(out));
    }
    let args = level_args(opts.level()).into_iter().map(String::from).collect();
    rewrite(ctx, input, args, &out, "").await?;
    let (before, after) = (std::fs::metadata(input)?.len(), std::fs::metadata(&out)?.len());
    if after >= before {
        return Err(ConvertError::NotSmaller(
            "This PDF is already compact; Nutshell couldn't make it smaller. Try the Strong level.".into(),
        ));
    }
    Ok(Produced::single(out))
}

/// Picture resolutions tried for a target size, best first.
const TARGET_DPI: [u32; 8] = [300, 200, 150, 120, 96, 72, 50, 36];

/// Arguments that downsample every picture above `dpi`.
fn dpi_args(dpi: u32) -> Vec<String> {
    let preset = match dpi {
        300.. => Level::Light,
        120..=299 => Level::Balanced,
        _ => Level::Strong,
    };
    let mut a: Vec<String> = level_args(preset).into_iter().map(String::from).collect();
    for kind in ["Color", "Gray"] {
        // later definitions win over the preset's
        a.push(format!("-dDownsample{kind}Images=true"));
        a.push(format!("-d{kind}ImageResolution={dpi}"));
        a.push(format!("-d{kind}ImageDownsampleThreshold=1.0"));
    }
    a
}

/// Find the highest picture resolution whose result fits in `target` bytes.
/// Ghostscript runs one at a time, three or four times in all.
async fn compress_to_size(ctx: &Ctx, input: &Path, target: u64, out: &Path) -> Result<(), ConvertError> {
    crate::conversion::check_above_target(input, target)?;
    let try_out = ctx.work.join("try.pdf");
    let (mut lo, mut hi) = (0, TARGET_DPI.len());
    let mut smallest = u64::MAX;
    while lo < hi {
        let mid = (lo + hi) / 2;
        let dpi = TARGET_DPI[mid];
        rewrite(ctx, input, dpi_args(dpi), &try_out, &format!(" at {dpi} dpi")).await?;
        let size = std::fs::metadata(&try_out)?.len();
        smallest = smallest.min(size);
        if size <= target {
            std::fs::rename(&try_out, out)?;
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    if !out.is_file() {
        return Err(crate::conversion::target_unreachable(target, smallest));
    }
    Ok(())
}

/// Run Ghostscript over `input` with `args`, writing `out`.
async fn rewrite(ctx: &Ctx, input: &Path, args: Vec<String>, out: &Path, at: &str) -> Result<(), ConvertError> {
    let set = tools::installed_set(Tool::Ghostscript).ok_or(ConvertError::MissingTool(Tool::Ghostscript))?;
    let mut args: Vec<OsString> = args.into_iter().map(OsString::from).collect();
    // '%' in the output name would be read as a page-number pattern.
    let mut o = OsString::from("-sOutputFile=");
    o.push(out.to_string_lossy().replace('%', "%%"));
    args.push(o);
    args.push(input.as_os_str().to_owned());

    ctx.report(Some(0.0), format!("Compressing PDF{at}"));
    let at = at.to_string();
    let progress = ctx.progress.clone();
    let mut total = 0u32;
    let mut said = String::new();
    let res = process::run(Spec::new(set[0]).args(args).timeout(Duration::from_secs(45 * 60)), &ctx.cancel, |line| {
        if said.len() < 2000 {
            said.push_str(line);
            said.push('\n');
        }
        // "Processing pages 1 through 12." then "Page 1", "Page 2", …
        if let Some(rest) = line.strip_prefix("Processing pages ") {
            total = rest.split_whitespace().nth(2).and_then(|n| n.trim_end_matches('.').parse().ok()).unwrap_or(0);
        } else if let Some(n) = line.strip_prefix("Page ").and_then(|n| n.trim().parse::<u32>().ok()) {
            if total > 0 {
                progress(crate::conversion::Progress {
                    fraction: Some((n as f32 / total as f32 * 0.95).min(0.95)),
                    stage: format!("Compressing page {n} of {total}{at}"),
                });
            }
        }
    })
    .await?;
    if !res.status.success() || !out.is_file() {
        let all = format!("{said}\n{}", res.stderr);
        let message = if all.to_lowercase().contains("password") {
            "This PDF is password-protected. Remove the password and try again."
        } else {
            "Ghostscript couldn't compress this PDF. It may be damaged."
        };
        return Err(ConvertError::engine(message, process::tail(&all)));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_pick_presets_and_never_rotate() {
        for l in [Level::Light, Level::Balanced, Level::Strong] {
            let a = level_args(l);
            assert!(a.contains(&"-dSAFER") && a.contains(&"-dAutoRotatePages=/None"));
        }
        assert!(level_args(Level::Balanced).contains(&"-dPDFSETTINGS=/ebook"));
        assert!(level_args(Level::Strong).contains(&"-dColorImageResolution=96"));
    }
}
