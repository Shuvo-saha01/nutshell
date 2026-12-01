//! PDF rendering and extraction with Poppler's command-line utilities.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::conversion::process::{self, Spec};
use crate::conversion::{ConvertError, ConvertOptions, Ctx, Produced};

pub struct PdfInfo {
    pub pages: u32,
}

pub async fn info(ctx: &Ctx, input: &Path) -> Result<PdfInfo, ConvertError> {
    let mut text = String::new();
    let out = process::run(
        Spec::new("pdfinfo").arg(input).timeout(Duration::from_secs(60)),
        &ctx.cancel,
        |l| {
            text.push_str(l);
            text.push('\n');
        },
    )
    .await?;
    if !out.status.success() {
        let tail = process::tail(&out.stderr);
        let msg = if tail.contains("Incorrect password") {
            "This PDF is password-protected."
        } else {
            "This PDF appears to be damaged and couldn't be read."
        };
        return Err(ConvertError::engine(msg, tail));
    }
    let pages = text
        .lines()
        .find_map(|l| l.strip_prefix("Pages:").map(|v| v.trim().parse::<u32>().unwrap_or(0)))
        .unwrap_or(0);
    if pages == 0 {
        return Err(ConvertError::engine("This PDF has no pages.", "pages=0"));
    }
    Ok(PdfInfo { pages })
}

/// Parse a page range like "1-3, 5, 8-" (1-based, inclusive). Empty → all.
pub fn parse_range(spec: Option<&str>, total: u32) -> Result<Vec<u32>, ConvertError> {
    let spec = spec.map(str::trim).unwrap_or("");
    if spec.is_empty() || spec.eq_ignore_ascii_case("all") {
        return Ok((1..=total).collect());
    }
    let bad = || ConvertError::InvalidInput(format!("“{spec}” isn't a valid page range. Use something like 1-3, 5."));
    let mut pages = Vec::new();
    for part in spec.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let (a, b) = match part.split_once('-') {
            Some((a, b)) => {
                let a = if a.trim().is_empty() { 1 } else { a.trim().parse().map_err(|_| bad())? };
                let b = if b.trim().is_empty() { total } else { b.trim().parse().map_err(|_| bad())? };
                (a, b)
            }
            None => {
                let n: u32 = part.parse().map_err(|_| bad())?;
                (n, n)
            }
        };
        if a == 0 || a > b {
            return Err(bad());
        }
        for p in a..=b.min(total) {
            if !pages.contains(&p) {
                pages.push(p);
            }
        }
    }
    if pages.is_empty() {
        return Err(ConvertError::InvalidInput(format!("The document only has {total} page(s).")));
    }
    Ok(pages)
}

pub async fn rasterize(ctx: &Ctx, input: &Path, to: &str, opts: &ConvertOptions) -> Result<Vec<Produced>, ConvertError> {
    ctx.report(None, "Reading PDF");
    let info = info(ctx, input).await?;
    let pages = parse_range(opts.page_range.as_deref(), info.pages)?;
    let dir = ctx.subdir("pages")?;
    let width = info.pages.to_string().len().max(2);
    let single = pages.len() == 1;
    let mut out = Vec::with_capacity(pages.len());

    for (i, &page) in pages.iter().enumerate() {
        ctx.check()?;
        ctx.report(Some(i as f32 / pages.len() as f32 * 0.95), format!("Rendering page {page} of {}", info.pages));
        let prefix = dir.join(format!("p{page:05}"));
        let mut spec = Spec::new("pdftoppm")
            .args(["-f".to_string(), page.to_string(), "-l".to_string(), page.to_string()])
            .args(["-r".to_string(), opts.dpi().to_string()])
            .arg("-singlefile")
            .timeout(Duration::from_secs(300));
        let produced_ext = match to {
            "jpg" => {
                spec = spec.arg("-jpeg").arg("-jpegopt").arg(format!("quality={},optimize=y", opts.quality()));
                "jpg"
            }
            "tiff" => {
                spec = spec.arg("-tiff").arg("-tiffcompression").arg("lzw");
                "tif"
            }
            _ => {
                spec = spec.arg("-png");
                "png"
            }
        };
        let spec = spec.arg(input).arg(&prefix);
        let res = process::run(spec, &ctx.cancel, |_| {}).await?;
        let rendered = PathBuf::from(format!("{}.{produced_ext}", prefix.display()));
        if !res.status.success() || !rendered.exists() {
            return Err(ConvertError::engine(
                format!("Page {page} couldn't be rendered. The PDF may be damaged."),
                process::tail(&res.stderr),
            ));
        }
        let final_path = if to == "webp" {
            let webp = dir.join(format!("p{page:05}.webp"));
            super::image::transcode_file(&rendered, &webp, "webp", opts.quality())?;
            let _ = std::fs::remove_file(&rendered);
            webp
        } else {
            rendered
        };
        let suffix = if single && info.pages == 1 { String::new() } else { format!("-{page:0width$}") };
        out.push(Produced { path: final_path, suffix });
    }
    Ok(out)
}

pub async fn to_text(ctx: &Ctx, input: &Path) -> Result<Vec<Produced>, ConvertError> {
    info(ctx, input).await?;
    ctx.report(None, "Extracting text");
    let out_path = ctx.work.join("out.txt");
    let res = process::run(
        Spec::new("pdftotext").args(["-layout", "-enc", "UTF-8"]).arg(input).arg(&out_path),
        &ctx.cancel,
        |_| {},
    )
    .await?;
    if !res.status.success() || !out_path.exists() {
        return Err(ConvertError::engine("The text couldn't be extracted from this PDF.", process::tail(&res.stderr)));
    }
    Ok(Produced::single(out_path))
}

/// One self-contained HTML file; `data_urls` embeds the page images.
async fn pdftohtml(ctx: &Ctx, input: &Path, base: &Path, data_urls: bool) -> Result<process::Output, ConvertError> {
    let mut args = vec!["-s", "-noframes"];
    if data_urls {
        args.push("-dataurls");
    }
    args.extend(["-q", "-enc", "UTF-8"]);
    process::run(Spec::new("pdftohtml").args(args).arg(input).arg(base), &ctx.cancel, |_| {}).await
}

pub async fn to_html(ctx: &Ctx, input: &Path) -> Result<Vec<Produced>, ConvertError> {
    info(ctx, input).await?;
    ctx.report(None, "Converting to HTML");
    let dir = ctx.subdir("html")?;
    let base = dir.join("out");
    let res = pdftohtml(ctx, input, &base, true).await?;
    let html = dir.join("out.html");
    // The common Windows builds of Poppler (the winget/conda ones) are
    // compiled without -dataurls and reject it with their usage text: let
    // them write image files, then embed those ourselves.
    #[cfg(windows)]
    let res = if !res.status.success() && res.stderr.contains("Usage: pdftohtml") {
        let res = pdftohtml(ctx, input, &base, false).await?;
        if res.status.success() && html.exists() {
            embed_images(&html)?;
        }
        res
    } else {
        res
    };
    if !res.status.success() || !html.exists() {
        return Err(ConvertError::engine("This PDF couldn't be converted to HTML.", process::tail(&res.stderr)));
    }
    Ok(Produced::single(html))
}

/// Replace `src="out001.png"`-style references to images next to `html`
/// with data: URLs, so the HTML stays a single self-contained file.
#[cfg(windows)]
fn embed_images(html: &Path) -> Result<(), ConvertError> {
    use base64::Engine;
    let dir = html.parent().unwrap_or(Path::new("."));
    let mut text = String::from_utf8_lossy(&std::fs::read(html)?).into_owned();
    for entry in std::fs::read_dir(dir)?.flatten() {
        let path = entry.path();
        let mime = match path.extension().and_then(|e| e.to_str()) {
            Some("png") => "image/png",
            Some("jpg") => "image/jpeg",
            _ => continue,
        };
        let needle = format!("src=\"{}\"", entry.file_name().to_string_lossy());
        if text.contains(&needle) {
            let data = base64::engine::general_purpose::STANDARD.encode(std::fs::read(&path)?);
            text = text.replace(&needle, &format!("src=\"data:{mime};base64,{data}\""));
        }
    }
    std::fs::write(html, text)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_ranges() {
        assert_eq!(parse_range(None, 3).unwrap(), vec![1, 2, 3]);
        assert_eq!(parse_range(Some("2"), 3).unwrap(), vec![2]);
        assert_eq!(parse_range(Some("1-2, 4"), 5).unwrap(), vec![1, 2, 4]);
        assert_eq!(parse_range(Some("3-"), 5).unwrap(), vec![3, 4, 5]);
        assert_eq!(parse_range(Some("-2"), 5).unwrap(), vec![1, 2]);
        assert_eq!(parse_range(Some("2-9"), 3).unwrap(), vec![2, 3]);
        assert_eq!(parse_range(Some("1,1,1"), 3).unwrap(), vec![1]);
        assert!(parse_range(Some("0"), 3).is_err());
        assert!(parse_range(Some("5"), 3).is_err());
        assert!(parse_range(Some("3-1"), 3).is_err());
        assert!(parse_range(Some("abc"), 3).is_err());
    }
}
