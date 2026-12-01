//! Built-in image → PDF writer.
//!
//! JPEG files are embedded byte-for-byte (DCTDecode), so there is no
//! generational quality loss. Other images are stored losslessly with Flate,
//! with transparency preserved as a soft mask.

use std::io::Write;
use std::path::{Path, PathBuf};

use flate2::{write::ZlibEncoder, Compression};
use lopdf::{dictionary, Document, Object, ObjectId, Stream};

use crate::conversion::{ConvertError, ConvertOptions, Ctx, Produced};

const MM: f32 = 72.0 / 25.4;
const MAX_PAGE: f32 = 14_400.0; // PDF implementation limit (200 in)

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PageSize {
    A4,
    Letter,
    Legal,
    /// Page matches the image (at 96 DPI).
    Fit,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Orientation {
    Auto,
    Portrait,
    Landscape,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fit {
    /// Scale to fit inside the margins, keeping aspect ratio.
    Contain,
    /// Fill the whole page, cropping overflow.
    Fill,
    /// Actual size at 96 DPI (scaled down only if it wouldn't fit).
    Original,
}

pub struct Layout {
    pub size: PageSize,
    pub orientation: Orientation,
    pub fit: Fit,
}

impl Layout {
    pub fn from_options(o: &ConvertOptions) -> Self {
        Layout {
            size: match o.page_size.as_deref() {
                Some("letter") => PageSize::Letter,
                Some("legal") => PageSize::Legal,
                Some("fit") => PageSize::Fit,
                _ => PageSize::A4,
            },
            orientation: match o.orientation.as_deref() {
                Some("portrait") => Orientation::Portrait,
                Some("landscape") => Orientation::Landscape,
                _ => Orientation::Auto,
            },
            fit: match o.image_fit.as_deref() {
                Some("fill") => Fit::Fill,
                Some("original") => Fit::Original,
                _ => Fit::Contain,
            },
        }
    }

    /// Page size and image placement (x, y, w, h) in points.
    pub fn place(&self, px_w: u32, px_h: u32) -> ((f32, f32), (f32, f32, f32, f32)) {
        let (iw, ih) = (px_w as f32 * 0.75, px_h as f32 * 0.75);
        if self.size == PageSize::Fit {
            let s = (MAX_PAGE / iw).min(MAX_PAGE / ih).min(1.0);
            let (w, h) = (iw * s, ih * s);
            return ((w, h), (0.0, 0.0, w, h));
        }
        let (mut pw, mut ph) = match self.size {
            PageSize::A4 => (210.0 * MM, 297.0 * MM),
            PageSize::Letter => (612.0, 792.0),
            PageSize::Legal => (612.0, 1008.0),
            PageSize::Fit => unreachable!(),
        };
        let landscape = match self.orientation {
            Orientation::Landscape => true,
            Orientation::Portrait => false,
            Orientation::Auto => px_w > px_h,
        };
        if landscape {
            std::mem::swap(&mut pw, &mut ph);
        }
        let margin = if self.fit == Fit::Fill { 0.0 } else { 10.0 * MM };
        let (aw, ah) = (pw - 2.0 * margin, ph - 2.0 * margin);
        let scale = match self.fit {
            Fit::Contain => (aw / iw).min(ah / ih),
            Fit::Fill => (pw / iw).max(ph / ih),
            Fit::Original => (aw / iw).min(ah / ih).min(1.0),
        };
        let (w, h) = (iw * scale, ih * scale);
        ((pw, ph), ((pw - w) / 2.0, (ph - h) / 2.0, w, h))
    }
}

/// Number of colour components of a baseline/progressive JPEG, read from its
/// SOF header. Used to decide whether the file can be embedded unchanged.
fn jpeg_components(data: &[u8]) -> Option<u8> {
    if !data.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut i = 2;
    while i + 9 < data.len() {
        if data[i] != 0xFF {
            return None;
        }
        let marker = data[i + 1];
        if marker == 0xFF {
            i += 1;
            continue;
        }
        let len = u16::from_be_bytes([data[i + 2], data[i + 3]]) as usize;
        if (0xC0..=0xCF).contains(&marker) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
            return data.get(i + 9).copied();
        }
        i += 2 + len;
    }
    None
}

fn flate(data: &[u8]) -> Result<Vec<u8>, ConvertError> {
    let mut e = ZlibEncoder::new(Vec::new(), Compression::default());
    e.write_all(data)?;
    Ok(e.finish()?)
}

fn raw_stream(dict: lopdf::Dictionary, content: Vec<u8>) -> Stream {
    let mut s = Stream::new(dict, content);
    s.allows_compression = false;
    s
}

/// Add one image as an XObject; returns its id and pixel size.
fn add_image(doc: &mut Document, path: &Path) -> Result<(ObjectId, u32, u32), ConvertError> {
    let bytes = std::fs::read(path)?;
    let decoded = super::image::decode(path)?;
    let img = decoded.image;
    let (w, h) = (img.width(), img.height());

    // Pass JPEG through unchanged when it's safe: RGB/greyscale and no EXIF
    // rotation (which the PDF wouldn't honour).
    let upright = {
        use image::ImageDecoder;
        image::ImageReader::new(std::io::Cursor::new(&bytes))
            .with_guessed_format()
            .ok()
            .and_then(|r| r.into_decoder().ok())
            .and_then(|mut d| d.orientation().ok())
            .map(|o| o == image::metadata::Orientation::NoTransforms)
            .unwrap_or(false)
    };
    if let (Some(comps @ (1 | 3)), true) = (jpeg_components(&bytes), upright) {
        let cs = if comps == 1 { "DeviceGray" } else { "DeviceRGB" };
        let stream = raw_stream(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Image",
                "Width" => w as i64, "Height" => h as i64,
                "ColorSpace" => cs, "BitsPerComponent" => 8, "Filter" => "DCTDecode",
            },
            bytes,
        );
        return Ok((doc.add_object(stream), w, h));
    }

    let mut dict = dictionary! {
        "Type" => "XObject", "Subtype" => "Image",
        "Width" => w as i64, "Height" => h as i64,
        "BitsPerComponent" => 8, "Filter" => "FlateDecode",
    };
    let grey = matches!(img.color(), image::ColorType::L8 | image::ColorType::L16 | image::ColorType::La8 | image::ColorType::La16);
    let pixels = if grey { img.to_luma8().into_raw() } else { img.to_rgb8().into_raw() };
    dict.set("ColorSpace", if grey { "DeviceGray" } else { "DeviceRGB" });
    if img.color().has_alpha() {
        let alpha: Vec<u8> = img.to_rgba8().pixels().map(|p| p[3]).collect();
        if alpha.iter().any(|&a| a != 255) {
            let mask = raw_stream(
                dictionary! {
                    "Type" => "XObject", "Subtype" => "Image",
                    "Width" => w as i64, "Height" => h as i64,
                    "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8, "Filter" => "FlateDecode",
                },
                flate(&alpha)?,
            );
            dict.set("SMask", doc.add_object(mask));
        }
    }
    Ok((doc.add_object(raw_stream(dict, flate(&pixels)?)), w, h))
}

pub fn write_pdf(images: &[PathBuf], layout: &Layout, out: &Path, mut on_page: impl FnMut(usize) -> Result<(), ConvertError>) -> Result<(), ConvertError> {
    let mut doc = Document::with_version("1.7");
    let pages_id = doc.new_object_id();
    let mut kids = Vec::new();

    for (i, path) in images.iter().enumerate() {
        on_page(i)?;
        let (img_id, w, h) = add_image(&mut doc, path)?;
        let ((pw, ph), (x, y, iw, ih)) = layout.place(w, h);
        let content = format!(
            "q 0 0 {pw:.3} {ph:.3} re W n {iw:.3} 0 0 {ih:.3} {x:.3} {y:.3} cm /Im0 Do Q"
        );
        let content_id = doc.add_object(Stream::new(dictionary! {}, content.into_bytes()));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), Object::Real(pw), Object::Real(ph)],
            "Resources" => dictionary! { "XObject" => dictionary! { "Im0" => img_id } },
            "Contents" => content_id,
        });
        kids.push(Object::Reference(page_id));
    }
    let count = kids.len() as i64;
    doc.objects.insert(pages_id, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }));
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog);
    let info = doc.add_object(dictionary! { "Producer" => Object::string_literal("Nutshell") });
    doc.trailer.set("Info", info);
    doc.compress();
    doc.save(out).map_err(|e| ConvertError::engine("The PDF couldn't be written.", e.to_string()))?;
    Ok(())
}

pub async fn images_to_pdf(ctx: &Ctx, inputs: &[PathBuf], opts: &ConvertOptions) -> Result<Vec<Produced>, ConvertError> {
    let layout = Layout::from_options(opts);
    let out = ctx.work.join("out.pdf");
    let out2 = out.clone();
    let inputs = inputs.to_vec();
    let n = inputs.len();
    let cancel = ctx.cancel.clone();
    let progress = ctx.progress.clone();
    tokio::task::spawn_blocking(move || {
        write_pdf(&inputs, &layout, &out2, |i| {
            if cancel.is_cancelled() {
                return Err(ConvertError::Cancelled);
            }
            progress(crate::conversion::Progress {
                fraction: Some(i as f32 / n as f32 * 0.95),
                stage: if n > 1 { format!("Adding image {} of {n}", i + 1) } else { "Creating PDF".into() },
            });
            Ok(())
        })
    })
    .await
    .map_err(|e| ConvertError::engine("The PDF writer crashed.", e.to_string()))??;
    Ok(Produced::single(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(size: PageSize, o: Orientation, fit: Fit) -> Layout {
        Layout { size, orientation: o, fit }
    }

    #[test]
    fn contain_keeps_aspect_and_centres() {
        let ((pw, ph), (x, y, w, h)) = layout(PageSize::A4, Orientation::Portrait, Fit::Contain).place(1000, 500);
        assert!((pw - 595.27).abs() < 0.1 && (ph - 841.89).abs() < 0.1);
        assert!((w / h - 2.0).abs() < 0.001);
        assert!((x - (pw - w) / 2.0).abs() < 0.01 && (y - (ph - h) / 2.0).abs() < 0.01);
        assert!(w <= pw - 2.0 * 10.0 * MM + 0.01);
    }

    #[test]
    fn auto_orientation_turns_page_for_wide_images() {
        let ((pw, ph), _) = layout(PageSize::Letter, Orientation::Auto, Fit::Contain).place(1600, 900);
        assert!(pw > ph);
        let ((pw, ph), _) = layout(PageSize::Letter, Orientation::Auto, Fit::Contain).place(900, 1600);
        assert!(pw < ph);
    }

    #[test]
    fn fill_covers_page() {
        let ((pw, ph), (_, _, w, h)) = layout(PageSize::A4, Orientation::Portrait, Fit::Fill).place(1000, 1000);
        assert!(w >= pw - 0.01 && h >= ph - 0.01);
    }

    #[test]
    fn original_never_upscales() {
        let (_, (_, _, w, h)) = layout(PageSize::A4, Orientation::Portrait, Fit::Original).place(100, 100);
        assert!((w - 75.0).abs() < 0.01 && (h - 75.0).abs() < 0.01);
    }

    #[test]
    fn fit_page_matches_image() {
        let ((pw, ph), _) = layout(PageSize::Fit, Orientation::Auto, Fit::Contain).place(800, 600);
        assert_eq!((pw, ph), (600.0, 450.0));
    }

    #[test]
    fn reads_jpeg_component_count() {
        let mut buf = Vec::new();
        let img = image::RgbImage::new(4, 4);
        image::codecs::jpeg::JpegEncoder::new(&mut buf).encode_image(&img).unwrap();
        assert_eq!(jpeg_components(&buf), Some(3));
        assert_eq!(jpeg_components(b"not a jpeg"), None);
    }
}
