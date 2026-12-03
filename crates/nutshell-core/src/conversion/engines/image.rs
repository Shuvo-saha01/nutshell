//! Built-in raster image conversion.
//!
//! Decoding/encoding uses the pure-Rust `image` crate (memory-safe decoders
//! for untrusted input), plus libwebp for lossy WebP. EXIF orientation is
//! applied so photos aren't rotated wrongly, and ICC colour profiles are
//! carried over where the output format supports them. AVIF is encoded with
//! the pure-Rust rav1e encoder.
//!
//! Also the same-format operations: resize and compress.

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use image::codecs::{bmp::BmpEncoder, gif::GifEncoder, ico::IcoEncoder, jpeg::JpegEncoder, png::PngEncoder, tiff::TiffEncoder};
use image::{DynamicImage, ImageDecoder, ImageEncoder, ImageReader, Limits, Rgba, RgbaImage};
use tokio_util::sync::CancellationToken;

use crate::conversion::{ConvertError, ConvertOptions, Ctx, Level, Produced};

/// Refuse to allocate more than this for a decoded image (≈ 16k×16k RGBA).
const MAX_ALLOC: u64 = 1024 * 1024 * 1024;

pub struct Decoded {
    pub image: DynamicImage,
    pub icc: Option<Vec<u8>>,
}

pub fn decode(path: &Path) -> Result<Decoded, ConvertError> {
    decode_with(path, true)
}

/// `orient`: apply the EXIF orientation. Off for images another tool has
/// already turned upright (HEIF decoders apply the photo's rotation).
pub fn decode_with(path: &Path, orient: bool) -> Result<Decoded, ConvertError> {
    let mut reader = ImageReader::open(path)?
        .with_guessed_format()
        .map_err(|e| ConvertError::engine("This image couldn't be read.", e.to_string()))?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_ALLOC);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(map_decode_err)?;
    let icc = decoder.icc_profile().ok().flatten();
    let orientation = decoder.orientation().ok().filter(|_| orient);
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
        "avif" => {
            // speed 7 of 1–10: a 12-megapixel photo in a few seconds
            let enc = image::codecs::avif::AvifEncoder::new_with_speed_quality(&mut w, 7, quality.min(100));
            if img.color().has_alpha() {
                let rgba = img.to_rgba8();
                enc.write_image(rgba.as_raw(), rgba.width(), rgba.height(), image::ExtendedColorType::Rgba8)
            } else {
                let rgb = img.to_rgb8();
                enc.write_image(rgb.as_raw(), rgb.width(), rgb.height(), image::ExtendedColorType::Rgb8)
            }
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

/// Width and height from the image's header, without decoding it.
pub fn dimensions(path: &Path) -> Option<(u32, u32)> {
    ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_dimensions().ok()
}

/// New dimensions for a resize option, or None when the image is already
/// no larger than asked. "50%" scales both sides; "1920" limits the longest
/// side. Never enlarges.
pub fn scaled_size(w: u32, h: u32, scale: &str) -> Result<Option<(u32, u32)>, ConvertError> {
    let bad = || ConvertError::InvalidInput(format!("“{scale}” isn't a valid size."));
    let scale = scale.trim();
    let (nw, nh) = if let Some(pct) = scale.strip_suffix('%') {
        let pct: f64 = pct.trim().parse().map_err(|_| bad())?;
        if !(1.0..100.0).contains(&pct) {
            return Err(bad());
        }
        ((w as f64 * pct / 100.0).round(), (h as f64 * pct / 100.0).round())
    } else {
        let side: u32 = scale.trim_end_matches("px").trim().parse().map_err(|_| bad())?;
        if side == 0 {
            return Err(bad());
        }
        let long = w.max(h);
        if long <= side {
            return Ok(None);
        }
        let k = side as f64 / long as f64;
        ((w as f64 * k).round(), (h as f64 * k).round())
    };
    Ok(Some(((nw as u32).max(1), (nh as u32).max(1))))
}

/// Quality used when an operation saves a lossy format again.
fn level_quality(level: Level) -> u8 {
    match level {
        Level::Light => 85,
        Level::Balanced => 75,
        Level::Strong => 60,
    }
}

pub async fn resize(ctx: &Ctx, input: &Path, format: &str, opts: &ConvertOptions) -> Result<Vec<Produced>, ConvertError> {
    ctx.report(None, "Resizing image");
    let input = input.to_path_buf();
    let out = ctx.work.join(format!("out.{format}"));
    let (out2, fmt) = (out.clone(), format.to_string());
    let scale = opts.scale.clone().unwrap_or_else(|| "50%".into());
    let quality = opts.quality.unwrap_or(90).clamp(1, 100);
    tokio::task::spawn_blocking(move || -> Result<(), ConvertError> {
        let d = decode(&input)?;
        let (w, h) = (d.image.width(), d.image.height());
        let Some((nw, nh)) = scaled_size(w, h, &scale)? else {
            return Err(ConvertError::NotSmaller(format!("This image is already {w}×{h}, no larger than {scale} pixels.")));
        };
        let small = d.image.resize_exact(nw, nh, image::imageops::FilterType::Lanczos3);
        encode(&small, d.icc.as_deref(), &fmt, quality, &out2)
    })
    .await
    .map_err(|e| ConvertError::engine("The image converter crashed.", e.to_string()))??;
    Ok(Produced::single(out))
}

pub async fn compress(ctx: &Ctx, input: &Path, format: &str, opts: &ConvertOptions) -> Result<Vec<Produced>, ConvertError> {
    ctx.report(None, "Compressing image");
    let input = input.to_path_buf();
    let out = ctx.work.join(format!("out.{format}"));
    let (out2, fmt) = (out.clone(), format.to_string());
    let level = opts.level();
    if let Some(target) = opts.target_size {
        crate::conversion::check_above_target(&input, target)?;
        ctx.report(None, "Finding the best quality for that size");
        let cancel = ctx.cancel.clone();
        tokio::task::spawn_blocking(move || compress_to_size(&decode(&input)?, &fmt, target, &out2, &cancel))
            .await
            .map_err(|e| ConvertError::engine("The image converter crashed.", e.to_string()))??;
        return Ok(Produced::single(out));
    }
    tokio::task::spawn_blocking(move || -> Result<(), ConvertError> {
        let d = decode(&input)?;
        match fmt.as_str() {
            "png" => compress_png(&d, level, &out2)?,
            _ => encode(&d.image, d.icc.as_deref(), &fmt, level_quality(level), &out2)?,
        }
        let before = std::fs::metadata(&input)?.len();
        let after = std::fs::metadata(&out2)?.len();
        if after >= before {
            return Err(ConvertError::NotSmaller(
                "This image is already well compressed; Nutshell couldn't make it smaller. Try a stronger level or Resize.".into(),
            ));
        }
        Ok(())
    })
    .await
    .map_err(|e| ConvertError::engine("The image converter crashed.", e.to_string()))??;
    Ok(Produced::single(out))
}

/// Below this JPG/WebP quality, fewer pixels look better than more artefacts.
const MIN_QUALITY: u8 = 35;
/// Images aren't shrunk below this many pixels on their shorter side.
const MIN_SIDE: f64 = 16.0;

/// Write `d` as `fmt` in at most `target` bytes, keeping as much as possible:
/// first the highest quality that fits at full size, and only if none does,
/// fewer pixels. One encoding is held at a time.
fn compress_to_size(d: &Decoded, fmt: &str, target: u64, out: &Path, cancel: &CancellationToken) -> Result<(), ConvertError> {
    let (w, h) = (d.image.width(), d.image.height());
    let mut factor = 1.0f64;
    loop {
        let shrunk;
        let img = if factor < 1.0 {
            let side = |v: u32| ((v as f64 * factor).round() as u32).max(1);
            shrunk = d.image.resize_exact(side(w), side(h), image::imageops::FilterType::Lanczos3);
            &shrunk
        } else {
            &d.image
        };
        let written = |r: Result<(), ConvertError>| -> Result<u64, ConvertError> {
            r?;
            if cancel.is_cancelled() {
                return Err(ConvertError::Cancelled);
            }
            Ok(std::fs::metadata(out)?.len())
        };
        let smallest = if fmt == "png" {
            if factor == 1.0 && written(encode(&lossless_reduce(img), d.icc.as_deref(), "png", 100, out))? <= target {
                return Ok(());
            }
            let size = written(write_palette_png(&img.to_rgba8(), out))?;
            if size <= target {
                return Ok(());
            }
            size
        } else {
            let at = |q: u8| written(encode(img, d.icc.as_deref(), fmt, q, out));
            let size = at(MIN_QUALITY)?;
            if size <= target {
                // highest quality that still fits
                let (mut lo, mut hi) = (MIN_QUALITY, 95);
                while lo < hi {
                    let mid = (lo + hi).div_ceil(2);
                    if at(mid)? <= target {
                        lo = mid;
                    } else {
                        hi = mid - 1;
                    }
                }
                at(lo)?;
                return Ok(());
            }
            size
        };
        if w.min(h) as f64 * factor <= MIN_SIDE {
            return Err(crate::conversion::target_unreachable(target, smallest));
        }
        // size grows roughly with the pixel count
        factor *= (target as f64 / smallest as f64).sqrt().clamp(0.3, 0.92);
        factor = factor.max(MIN_SIDE / w.min(h) as f64);
    }
}

/// PNG: Light re-encodes with the best compression; Balanced also drops
/// what the pixels don't use (an opaque alpha channel, colour in a grey
/// image, 16-bit depth beyond 8-bit content) — both keep every pixel. Strong
/// reduces the image to a 256-colour palette.
fn compress_png(d: &Decoded, level: Level, out: &Path) -> Result<(), ConvertError> {
    let img = &d.image;
    match level {
        Level::Light => encode(img, d.icc.as_deref(), "png", 100, out),
        Level::Balanced => encode(&lossless_reduce(img), d.icc.as_deref(), "png", 100, out),
        Level::Strong => write_palette_png(&img.to_rgba8(), out),
    }
}

/// The smallest pixel layout that holds exactly the same image.
fn lossless_reduce(img: &DynamicImage) -> DynamicImage {
    let deep = matches!(img.color().bytes_per_pixel() / img.color().channel_count().max(1), 2 | 4);
    if deep {
        // 16-bit images whose values are all exact 8-bit values lose nothing at 8 bits
        let as16 = img.to_rgba16();
        if !as16.as_raw().iter().all(|v| v % 257 == 0) {
            return img.clone();
        }
    }
    let rgba = img.to_rgba8();
    let opaque = rgba.pixels().all(|p| p[3] == 255);
    let grey = rgba.pixels().all(|p| p[0] == p[1] && p[1] == p[2]);
    match (grey, opaque) {
        (true, true) => DynamicImage::ImageLuma8(img.to_luma8()),
        (true, false) => DynamicImage::ImageLumaA8(img.to_luma_alpha8()),
        (false, true) => DynamicImage::ImageRgb8(img.to_rgb8()),
        (false, false) => DynamicImage::ImageRgba8(rgba),
    }
}

fn write_palette_png(rgba: &RgbaImage, out: &Path) -> Result<(), ConvertError> {
    let nq = color_quant::NeuQuant::new(10, 256, rgba.as_raw());
    let indices: Vec<u8> = rgba.pixels().map(|p| nq.index_of(&p.0) as u8).collect();
    let map = nq.color_map_rgba();
    let (entries, _) = map.as_chunks::<4>();
    let palette: Vec<u8> = entries.iter().flat_map(|c| [c[0], c[1], c[2]]).collect();
    let alpha: Vec<u8> = entries.iter().map(|c| c[3]).collect();
    let file = BufWriter::new(File::create(out)?);
    let mut enc = png::Encoder::new(file, rgba.width(), rgba.height());
    enc.set_color(png::ColorType::Indexed);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_palette(palette);
    if alpha.iter().any(|&a| a < 255) {
        enc.set_trns(alpha);
    }
    enc.set_compression(png::Compression::High);
    enc.set_filter(png::Filter::NoFilter);
    let mut w = enc.write_header().map_err(enc_err)?;
    w.write_image_data(&indices).map_err(enc_err)?;
    w.finish().map_err(enc_err)?;
    Ok(())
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
        for to in ["png", "jpg", "webp", "bmp", "tiff", "gif", "ico", "avif"] {
            let p = dir.path().join(format!("o.{to}"));
            encode(&sample(true), None, to, 85, &p).unwrap();
            if to == "avif" {
                // no built-in AVIF decoder: check the container instead
                assert_eq!(&std::fs::read(&p).unwrap()[4..12], b"ftypavif");
                continue;
            }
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
    fn resize_sizes() {
        assert_eq!(scaled_size(4000, 3000, "50%").unwrap(), Some((2000, 1500)));
        assert_eq!(scaled_size(4000, 3000, "1920").unwrap(), Some((1920, 1440)));
        assert_eq!(scaled_size(3000, 4000, "1920").unwrap(), Some((1440, 1920)));
        assert_eq!(scaled_size(800, 600, "1920").unwrap(), None);
        assert_eq!(scaled_size(3, 1, "25%").unwrap(), Some((1, 1)));
        for bad in ["0", "150%", "x", "0%"] {
            assert!(scaled_size(10, 10, bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn png_reductions_keep_every_pixel() {
        let mut grey = RgbaImage::new(8, 8);
        for (x, _, p) in grey.enumerate_pixels_mut() {
            *p = Rgba([x as u8 * 30, x as u8 * 30, x as u8 * 30, 255]);
        }
        let reduced = lossless_reduce(&DynamicImage::ImageRgba8(grey.clone()));
        assert!(matches!(reduced, DynamicImage::ImageLuma8(_)));
        assert_eq!(reduced.to_rgba8(), grey);
        let with_alpha = sample(true);
        assert_eq!(lossless_reduce(&with_alpha).to_rgba8(), with_alpha.to_rgba8());
    }

    #[test]
    fn palette_png_decodes() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("q.png");
        write_palette_png(&sample(true).to_rgba8(), &p).unwrap();
        let back = decode(&p).unwrap().image;
        assert_eq!((back.width(), back.height()), (40, 30));
        // transparency survives quantisation
        assert_eq!(back.to_rgba8().get_pixel(0, 0)[3], 0);
    }

    #[test]
    fn unpremultiply_restores_colour() {
        let img = unpremultiply(1, 1, &[64, 0, 0, 128]);
        assert_eq!(img.get_pixel(0, 0).0, [128, 0, 0, 128]);
    }
}
