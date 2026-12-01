//! SVG rasterisation with resvg (pure Rust; never fetches remote resources).

use std::path::Path;

use image::DynamicImage;
use resvg::{tiny_skia, usvg};

use crate::conversion::{ConvertError, ConvertOptions, Ctx, Produced};

const MAX_SIDE: f32 = 16_384.0;

pub fn render(input: &Path, dpi: u32) -> Result<DynamicImage, ConvertError> {
    let data = std::fs::read(input)?;
    let mut opt = usvg::Options { resources_dir: input.parent().map(Path::to_path_buf), ..Default::default() };
    opt.fontdb_mut().load_system_fonts();
    let tree = usvg::Tree::from_data(&data, &opt)
        .map_err(|e| ConvertError::engine("This SVG file is damaged or uses unsupported features.", e.to_string()))?;
    let size = tree.size();
    let mut scale = dpi as f32 / 96.0;
    let longest = size.width().max(size.height()) * scale;
    if longest > MAX_SIDE {
        scale *= MAX_SIDE / longest;
    }
    let (w, h) = ((size.width() * scale).ceil().max(1.0) as u32, (size.height() * scale).ceil().max(1.0) as u32);
    let mut pixmap = tiny_skia::Pixmap::new(w, h).ok_or_else(|| ConvertError::engine("The SVG has an invalid size.", format!("{w}x{h}")))?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    Ok(DynamicImage::ImageRgba8(super::image::unpremultiply(w, h, pixmap.data())))
}

pub async fn convert(ctx: &Ctx, input: &Path, to: &str, opts: &ConvertOptions) -> Result<Vec<Produced>, ConvertError> {
    ctx.report(None, "Rendering SVG");
    let input = input.to_path_buf();
    let out = ctx.work.join(format!("out.{to}"));
    let (out2, to2, dpi, q) = (out.clone(), to.to_string(), opts.dpi.unwrap_or(96).clamp(36, 1200), opts.quality());
    tokio::task::spawn_blocking(move || {
        let img = render(&input, dpi)?;
        super::image::encode(&img, None, &to2, q, &out2)
    })
    .await
    .map_err(|e| ConvertError::engine("The SVG renderer crashed.", e.to_string()))??;
    Ok(Produced::single(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_at_requested_dpi() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.svg");
        std::fs::write(&p, r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="50"><rect width="100" height="50" fill="#f00"/></svg>"##).unwrap();
        let img = render(&p, 192).unwrap();
        assert_eq!((img.width(), img.height()), (200, 100));
        assert_eq!(img.to_rgba8().get_pixel(10, 10).0, [255, 0, 0, 255]);
    }

    #[test]
    fn invalid_svg_errors() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("b.svg");
        std::fs::write(&p, "<svg><unclosed").unwrap();
        assert!(render(&p, 96).is_err());
    }
}
