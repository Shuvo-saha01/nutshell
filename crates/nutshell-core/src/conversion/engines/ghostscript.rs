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
    let set = tools::installed_set(Tool::Ghostscript).ok_or(ConvertError::MissingTool(Tool::Ghostscript))?;
    let out = ctx.work.join("out.pdf");
    let mut args: Vec<OsString> = level_args(opts.level()).into_iter().map(OsString::from).collect();
    // '%' in the output name would be read as a page-number pattern.
    let mut o = OsString::from("-sOutputFile=");
    o.push(out.to_string_lossy().replace('%', "%%"));
    args.push(o);
    args.push(input.as_os_str().to_owned());

    ctx.report(Some(0.0), "Compressing PDF");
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
                    stage: format!("Compressing page {n} of {total}"),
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
    let (before, after) = (std::fs::metadata(input)?.len(), std::fs::metadata(&out)?.len());
    if after >= before {
        return Err(ConvertError::NotSmaller(
            "This PDF is already compact; Nutshell couldn't make it smaller. Try the Strong level.".into(),
        ));
    }
    Ok(Produced::single(out))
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
