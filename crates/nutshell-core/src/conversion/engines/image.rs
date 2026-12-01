//! Built-in raster image conversion.
//!
//! Decoding/encoding uses the pure-Rust `image` crate (memory-safe decoders
//! for untrusted input), plus libwebp for lossy WebP. EXIF orientation is
//! applied so photos aren't rotated wrongly, and ICC colour profiles are
//! carried over where the output format supports them.

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use image::codecs::{bmp::BmpEncoder, gif::GifEncoder, ico::IcoEncoder, jpeg::JpegEncoder, png::PngEncoder, tiff::TiffEncoder};
use image::{DynamicImage, ImageDecoder, ImageEncoder, ImageReader, Limits, Rgba, RgbaImage};

use crate::conversion::{ConvertError, ConvertOptions, Ctx, Produced};

/// Refuse to allocate more than this for a decoded image (≈ 16k×16k RGBA).
const MAX_ALLOC: u64 = 1024 * 1024 * 1024;

pub struct Decoded {
    pub image: DynamicImage,
    pub icc: Option<Vec<u8>>,
}

pub fn decode(path: &Path) -> Result<Decoded, ConvertError> {
    let mut reader = ImageReader::open(path)?
        .with_guessed_format()
        .map_err(|e| ConvertError::engine("This image couldn't be read.", e.to_string()))?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_ALLOC);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(map_decode_err)?;
    let icc = decoder.icc_profile().ok().flatten();
    let orientation = decoder.orientation().ok();
    let mut image = DynamicImage::from_decoder(decoder).map_err(map_decode_err)?;
    if let Some(o) = orientation {
        image.apply_orientation(o);
    }
    Ok(Decoded { image, icc })
}

fn map_decode_err(e: image::ImageError) -> ConvertError {
    match e {
        image::ImageError::Limits(_) => ConvertError::engine("This image is too large to convert.", e.to_string()),
        image::ImageError::Unsupported(_) => {
            ConvertError::engine("This image uses a variant of its format that isn't supported.", e.to_string())
        }
        _ => ConvertError::engine("This image appears to be damaged and couldn't be read.", e.to_string()),
    }
}

fn enc_err(e: impl std::fmt::Display) -> ConvertError {
    ConvertError::engine("The image couldn't be saved in the requested format.", e.to_string())
}

/// Composite onto white — for formats without alpha (JPG, BMP-for-compat).
pub fn flatten(img: &DynamicImage) -> image::RgbImage {
    if !img.color().has_alpha() {
        return img.to_rgb8();
    }
    let rgba = img.to_rgba8();
    let mut out = image::RgbImage::new(rgba.width(), rgba.height());
    for (x, y, p) in rgba.enumerate_pixels() {
        let a = p[3] as u32;
        let blend = |c: u8| ((c as u32 * a + 255 * (255 - a)) / 255) as u8;
        out.put_pixel(x, y, image::Rgb([blend(p[0]), blend(p[1]), blend(p[2])]));
    }
    out
}

pub fn encode(img: &DynamicImage, icc: Option<&[u8]>, to: &str, quality: u8, out: &Path) -> Result<(), ConvertError> {
    let file = File::create(out)?;
    let mut w = BufWriter::new(file);
    match to {
        "png" => {
            let mut enc = PngEncoder::new_with_quality(&mut w, image::codecs::png::CompressionType::Best, image::codecs::png::FilterType::Adaptive);
            if let Some(icc) = icc {
                let _ = enc.set_icc_profile(icc.to_vec());
            }
            // 16-bit and float images: keep 16-bit where PNG supports it.
            let img = match img {
                DynamicImage::ImageRgb32F(_) | DynamicImage::ImageRgba32F(_) => DynamicImage::ImageRgba16(img.to_rgba16()),
                other => other.clone(),
            };
            enc.write_image(img.as_bytes(), img.width(), img.height(), img.color().into()).map_err(enc_err)?;
        }
        "jpg" => {
            let rgb = flatten(img);
            let mut enc = JpegEncoder::new_with_quality(&mut w, quality);
            if let Some(icc) = icc {
                let _ = enc.set_icc_profile(icc.to_vec());
            }
            enc.write_image(rgb.as_raw(), rgb.width(), rgb.height(), image::ExtendedColorType::Rgb8).map_err(enc_err)?;
        }
        "webp" => {
            drop(w);
            let rgba;
            let rgb;
            let encoder = if img.color().has_alpha() {
                rgba = img.to_rgba8();
                webp::Encoder::from_rgba(rgba.as_raw(), rgba.width(), rgba.height())
            } else {
                rgb = img.to_rgb8();
                webp::Encoder::from_rgb(rgb.as_raw(), rgb.width(), rgb.height())
            };
            let mem = if quality >= 100 { encoder.encode_lossless() } else { encoder.encode(quality as f32) };
            std::fs::write(out, &*mem)?;
            return Ok(());
        }
        "bmp" => {
            let rgba = img.to_rgba8();
            if img.color().has_alpha() {
                BmpEncoder::new(&mut w).write_image(rgba.as_raw(), rgba.width(), rgba.height(), image::ExtendedColorType::Rgba8)
            } else {
                let rgb = img.to_rgb8();
                BmpEncoder::new(&mut w).write_image(rgb.as_raw(), rgb.width(), rgb.height(), image::ExtendedColorType::Rgb8)
            }
            .map_err(enc_err)?;
        }
        "tiff" => {
            let img = match img {
                DynamicImage::ImageLuma8(_) | DynamicImage::ImageRgb8(_) | DynamicImage::ImageRgba8(_) | DynamicImage::ImageRgb16(_) | DynamicImage::ImageRgba16(_) | DynamicImage::ImageLuma16(_) => img.clone(),
                _ if img.color().has_alpha() => DynamicImage::ImageRgba8(img.to_rgba8()),
                _ => DynamicImage::ImageRgb8(img.to_rgb8()),
            };
            TiffEncoder::new(&mut w)
                .write_image(img.as_bytes(), img.width(), img.height(), img.color().into())
                .map_err(enc_err)?;
        }
        "gif" => {
            let rgba = img.to_rgba8();
            let mut enc = GifEncoder::new_with_speed(&mut w, 10);
            enc.encode(rgba.as_raw(), rgba.width(), rgba.height(), image::ExtendedColorType::Rgba8).map_err(enc_err)?;
        }
        "ico" => {
            let img = if img.width() > 256 || img.height() > 256 {
                img.resize(256, 256, image::imageops::FilterType::Lanczos3)
            } else {
                img.clone()
            };
            let rgba = img.to_rgba8();
            IcoEncoder::new(&mut w)
                .write_image(rgba.as_raw(), rgba.width(), rgba.height(), image::ExtendedColorType::Rgba8)
                .map_err(enc_err)?;
        }
        other => return Err(ConvertError::engine("Unsupported image output format.", other.to_string())),
    }
    use std::io::Write;
    w.flush()?;
    Ok(())
}

/// Synchronous file → file transcode, used by other engines too.
pub fn transcode_file(input: &Path, out: &Path, to: &str, quality: u8) -> Result<(), ConvertError> {
    let d = decode(input)?;
    encode(&d.image, d.icc.as_deref(), to, quality, out)
}

pub async fn convert(ctx: &Ctx, input: &Path, to: &str, opts: &ConvertOptions) -> Result<Vec<Produced>, ConvertError> {
    ctx.report(None, "Converting image");
    let input = input.to_path_buf();
    let out = ctx.work.join(format!("out.{to}"));
    let out2 = out.clone();
    let to2 = to.to_string();
    let q = opts.quality();
    // CPU-bound: keep it off the async runtime threads.
    tokio::task::spawn_blocking(move || transcode_file(&input, &out2, &to2, q))
        .await
        .map_err(|e| ConvertError::engine("The image converter crashed.", e.to_string()))??;
    Ok(Produced::single(out))
}

/// Convert premultiplied RGBA (tiny-skia) to straight RGBA.
pub fn unpremultiply(width: u32, height: u32, data: &[u8]) -> RgbaImage {
    let mut img = RgbaImage::new(width, height);
    for i in 0..data.len() / 4 {
        let px = &data[i * 4..i * 4 + 4];
        let a = px[3];
        let un = |c: u8| if a == 0 { 0 } else { ((c as u32 * 255 + a as u32 / 2) / a as u32).min(255) as u8 };
        img.put_pixel(i as u32 % width, i as u32 / width, Rgba([un(px[0]), un(px[1]), un(px[2]), a]));
    }
    img
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(alpha: bool) -> DynamicImage {
        let mut img = RgbaImage::new(40, 30);
        for (x, y, p) in img.enumerate_pixels_mut() {
            *p = Rgba([(x * 6) as u8, (y * 8) as u8, 128, if alpha && x < 20 { 0 } else { 255 }]);
        }
        DynamicImage::ImageRgba8(img)
    }

    #[test]
    fn roundtrip_all_raster_formats() {
        let dir = tempfile::tempdir().unwrap();
        for to in ["png", "jpg", "webp", "bmp", "tiff", "gif", "ico"] {
            let p = dir.path().join(format!("o.{to}"));
            encode(&sample(true), None, to, 85, &p).unwrap();
            let back = decode(&p).unwrap().image;
            assert_eq!((back.width(), back.height()), (40, 30), "{to}");
            let fmt = image::ImageFormat::from_path(&p).unwrap();
            assert_eq!(image::guess_format(&std::fs::read(&p).unwrap()).unwrap(), fmt, "{to} signature");
        }
    }

    #[test]
    fn jpg_flattens_transparency_to_white() {
        let rgb = flatten(&sample(true));
        assert_eq!(rgb.get_pixel(0, 0).0, [255, 255, 255]);
    }

    #[test]
    fn ico_is_capped_at_256() {
        let dir = tempfile::tempdir().unwrap();
        let big = DynamicImage::ImageRgba8(RgbaImage::new(1000, 500));
        let p = dir.path().join("i.ico");
        encode(&big, None, "ico", 90, &p).unwrap();
        let back = decode(&p).unwrap().image;
        assert_eq!((back.width(), back.height()), (256, 128));
    }

    #[test]
    fn corrupt_image_gives_friendly_error() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("bad.png");
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        bytes.extend_from_slice(&[0xde, 0xad, 0xbe, 0xef, 1, 2, 3]);
        std::fs::write(&p, bytes).unwrap();
        let err = decode(&p).err().unwrap();
        assert!(err.to_string().contains("damaged"), "{err}");
    }

    #[test]
    fn unpremultiply_restores_colour() {
        let img = unpremultiply(1, 1, &[64, 0, 0, 128]);
        assert_eq!(img.get_pixel(0, 0).0, [128, 0, 0, 128]);
    }
}
