//! Content-based file type detection.
//!
//! File extensions are a hint, not proof. We read the file's leading bytes
//! (and for ZIP containers, the archive directory) to establish what the file
//! actually is, then reconcile that with the extension.

use std::fs::File;
use std::io::{Read, Seek};
use std::path::Path;

use serde::Serialize;

use super::{by_extension, by_id, Format};

const SNIFF_LEN: usize = 16 * 1024;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Detection {
    /// The format we will treat the file as.
    pub format: &'static str,
    /// Format implied by the file name, if any.
    pub declared: Option<&'static str>,
    /// True when the file's content disagrees with its extension.
    pub mismatch: bool,
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum DetectError {
    #[error("the file could not be read")]
    Unreadable,
    #[error("the file is empty")]
    Empty,
    #[error("this file does not look like a valid {0} file")]
    ContentMismatch(&'static str),
    #[error("this file type is not supported")]
    Unsupported,
}

/// Groups of formats that share a container signature; within a group we
/// trust the extension because the bytes can't reliably tell them apart.
const FAMILIES: &[&[&str]] = &[
    &["mp4", "mov", "m4a"],
    &["ogg", "opus"],
    &["mkv", "webm"],
    &["doc", "xls", "ppt"],
    &["txt", "csv", "md", "html", "svg"],
];

fn same_family(a: &str, b: &str) -> bool {
    a == b || FAMILIES.iter().any(|f| f.contains(&a) && f.contains(&b))
}

pub fn detect(path: &Path) -> Result<Detection, DetectError> {
    let declared: Option<&'static Format> = path
        .extension()
        .and_then(|e| e.to_str())
        .and_then(by_extension);

    let mut file = File::open(path).map_err(|_| DetectError::Unreadable)?;
    let mut head = Vec::with_capacity(SNIFF_LEN);
    (&mut file)
        .take(SNIFF_LEN as u64)
        .read_to_end(&mut head)
        .map_err(|_| DetectError::Unreadable)?;
    if head.is_empty() {
        return Err(DetectError::Empty);
    }

    let sniffed = sniff_binary(&head, &mut file);
    let declared_id = declared.map(|f| f.id);

    match (sniffed, declared_id) {
        (Some(s), Some(d)) if same_family(s, d) => Ok(Detection { format: d, declared: Some(d), mismatch: false }),
        (Some(s), d) => Ok(Detection { format: s, declared: d, mismatch: d.is_some() }),
        (None, Some(d)) => {
            if is_text_format(d) {
                if looks_like_text(&head) {
                    if d == "svg" && !contains_ci(&head, b"<svg") {
                        return Err(DetectError::ContentMismatch(by_id(d).unwrap().label));
                    }
                    Ok(Detection { format: d, declared: Some(d), mismatch: false })
                } else {
                    Err(DetectError::ContentMismatch(by_id(d).unwrap().label))
                }
            } else if looks_like_text(&head) {
                // e.g. "notes.pdf" that is really plain text
                Ok(Detection { format: text_guess(&head), declared: Some(d), mismatch: true })
            } else {
                Err(DetectError::ContentMismatch(by_id(d).unwrap().label))
            }
        }
        (None, None) => {
            if looks_like_text(&head) {
                Ok(Detection { format: text_guess(&head), declared: None, mismatch: false })
            } else {
                Err(DetectError::Unsupported)
            }
        }
    }
}

fn is_text_format(id: &str) -> bool {
    matches!(id, "txt" | "csv" | "md" | "html" | "svg")
}

fn text_guess(head: &[u8]) -> &'static str {
    let trimmed: Vec<u8> = head.iter().copied().skip_while(|b| b.is_ascii_whitespace()).take(512).collect();
    if contains_ci(&trimmed, b"<svg") {
        "svg"
    } else if contains_ci(&trimmed, b"<!doctype html") || contains_ci(&trimmed, b"<html") {
        "html"
    } else {
        "txt"
    }
}

fn contains_ci(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w.eq_ignore_ascii_case(needle))
}

/// Heuristic: no NUL bytes and mostly valid UTF-8 (allowing a truncated
/// trailing multibyte sequence) or printable Latin-1.
pub fn looks_like_text(head: &[u8]) -> bool {
    let head = head.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(head);
    if head.contains(&0) {
        return false;
    }
    match std::str::from_utf8(head) {
        Ok(_) => true,
        Err(e) if e.error_len().is_none() => true, // truncated at buffer end
        Err(_) => {
            let ctrl = head.iter().filter(|&&b| b < 0x09 || (0x0E..0x20).contains(&b)).count();
            ctrl * 100 / head.len().max(1) < 2
        }
    }
}

fn sniff_binary(head: &[u8], file: &mut File) -> Option<&'static str> {
    if head.starts_with(b"%PDF-") || head.windows(5).take(1024).any(|w| w == b"%PDF-") {
        return Some("pdf");
    }
    if head.starts_with(b"{\\rtf") {
        return Some("rtf");
    }
    if head.starts_with(b"PK\x03\x04") {
        return sniff_zip(file);
    }
    if let Some(f) = sniff_heif(head) {
        return Some(f);
    }
    let kind = infer::get(head)?;
    Some(match kind.mime_type() {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/webp" => "webp",
        "image/bmp" => "bmp",
        "image/tiff" => "tiff",
        "image/gif" => "gif",
        "image/vnd.microsoft.icon" | "image/x-icon" => "ico",
        "video/mp4" => "mp4",
        "video/quicktime" => "mov",
        "audio/m4a" | "audio/x-m4a" | "audio/mp4" => "m4a",
        "video/webm" => "webm",
        "video/x-matroska" => "mkv",
        "video/x-msvideo" => "avi",
        "audio/mpeg" => "mp3",
        "audio/x-wav" | "audio/wav" => "wav",
        "audio/x-flac" | "audio/flac" => "flac",
        "audio/ogg" | "audio/opus" => "ogg",
        "application/msword" | "application/x-ole-storage" => "doc",
        "application/vnd.ms-excel" => "xls",
        "application/vnd.ms-powerpoint" => "ppt",
        "application/rtf" => "rtf",
        _ => return None,
    })
}

/// HEIF still images (HEIC photos, AVIF) by the brands of their `ftyp` box.
/// MP4/QuickTime files share the box but never carry these brands.
fn sniff_heif(head: &[u8]) -> Option<&'static str> {
    if head.len() < 16 || &head[4..8] != b"ftyp" {
        return None;
    }
    let size = u32::from_be_bytes(head[0..4].try_into().ok()?) as usize;
    let end = size.clamp(16, head.len());
    // major brand, minor version, then compatible brands
    let (compatible, _) = head[16..end].as_chunks::<4>();
    let brands: Vec<&[u8]> = std::iter::once(&head[8..12]).chain(compatible.iter().map(|b| &b[..])).collect();
    let has = |names: &[&[u8]]| brands.iter().any(|b| names.contains(b));
    if has(&[b"avif", b"avis"]) {
        Some("avif")
    } else if has(&[b"heic", b"heix", b"heim", b"heis", b"hevc", b"hevx", b"mif1", b"msf1"]) {
        Some("heic")
    } else {
        None
    }
}

/// Distinguish OOXML / ODF / EPUB documents by peeking inside the ZIP.
fn sniff_zip(file: &mut File) -> Option<&'static str> {
    file.rewind().ok()?;
    let mut zip = zip::ZipArchive::new(&mut *file).ok()?;

    if let Ok(mut entry) = zip.by_name("mimetype") {
        let mut mime = String::new();
        entry.by_ref().take(128).read_to_string(&mut mime).ok()?;
        return match mime.trim() {
            "application/vnd.oasis.opendocument.text" => Some("odt"),
            "application/vnd.oasis.opendocument.spreadsheet" => Some("ods"),
            "application/vnd.oasis.opendocument.presentation" => Some("odp"),
            "application/epub+zip" => Some("epub"),
            _ => None,
        };
    }
    let names: Vec<String> = zip.file_names().map(str::to_owned).collect();
    if names.iter().any(|n| n == "[Content_Types].xml") {
        if names.iter().any(|n| n.starts_with("word/")) {
            return Some("docx");
        }
        if names.iter().any(|n| n.starts_with("xl/")) {
            return Some("xlsx");
        }
        if names.iter().any(|n| n.starts_with("ppt/")) {
            return Some("pptx");
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write(name: &str, bytes: &[u8]) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join(name);
        std::fs::File::create(&p).unwrap().write_all(bytes).unwrap();
        (dir, p)
    }

    #[test]
    fn detects_pdf_by_content() {
        let (_d, p) = write("x.pdf", b"%PDF-1.7\n%...");
        assert_eq!(detect(&p).unwrap().format, "pdf");
    }

    #[test]
    fn png_renamed_to_jpg_is_detected_as_png() {
        let (_d, p) = write("photo.jpg", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x02\0\0\0");
        let d = detect(&p).unwrap();
        assert_eq!(d.format, "png");
        assert!(d.mismatch);
    }

    #[test]
    fn garbage_with_pdf_extension_is_rejected() {
        let (_d, p) = write("broken.pdf", &[0x00, 0xFF, 0x13, 0x37, 0x00, 0x01]);
        assert_eq!(detect(&p).unwrap_err(), DetectError::ContentMismatch("PDF"));
    }

    #[test]
    fn empty_file_is_rejected() {
        let (_d, p) = write("empty.docx", b"");
        assert_eq!(detect(&p).unwrap_err(), DetectError::Empty);
    }

    #[test]
    fn csv_is_text() {
        let (_d, p) = write("data.csv", "name,city\nZoë,Köln\n".as_bytes());
        assert_eq!(detect(&p).unwrap().format, "csv");
    }

    #[test]
    fn svg_requires_svg_element() {
        let (_d, p) = write("a.svg", b"<?xml version=\"1.0\"?><svg xmlns=\"http://www.w3.org/2000/svg\"/>");
        assert_eq!(detect(&p).unwrap().format, "svg");
        let (_d2, p2) = write("b.svg", b"just words");
        assert!(detect(&p2).is_err());
    }

    #[test]
    fn unknown_extension_text_is_txt() {
        let (_d, p) = write("README", b"hello world");
        assert_eq!(detect(&p).unwrap().format, "txt");
    }

    #[test]
    fn binary_unknown_is_unsupported() {
        let (_d, p) = write("blob.bin", &[0u8, 1, 2, 3, 0, 0, 7]);
        assert_eq!(detect(&p).unwrap_err(), DetectError::Unsupported);
    }

    fn ftyp(major: &[u8; 4], compat: &[&[u8; 4]]) -> Vec<u8> {
        let size = 16 + 4 * compat.len();
        let mut b = (size as u32).to_be_bytes().to_vec();
        b.extend_from_slice(b"ftyp");
        b.extend_from_slice(major);
        b.extend_from_slice(&[0, 0, 0, 0]);
        for c in compat {
            b.extend_from_slice(*c);
        }
        b.extend_from_slice(&[0, 0, 0, 8, b'm', b'e', b't', b'a']);
        b
    }

    #[test]
    fn heif_brands() {
        let (_d, p) = write("IMG_0001.HEIC", &ftyp(b"heic", &[b"mif1", b"heic"]));
        assert_eq!(detect(&p).unwrap().format, "heic");
        let (_d, p) = write("x.avif", &ftyp(b"avif", &[b"mif1", b"miaf"]));
        assert_eq!(detect(&p).unwrap().format, "avif");
        // generic HEIF major brand with AVIF content
        let (_d, p) = write("y.heif", &ftyp(b"mif1", &[b"avif", b"mif1"]));
        let d = detect(&p).unwrap();
        assert_eq!((d.format, d.mismatch), ("avif", true));
        // an MP4 is not mistaken for HEIF
        let (_d, p) = write("v.mp4", &ftyp(b"isom", &[b"isom", b"iso2", b"mp41"]));
        assert_ne!(detect(&p).map(|d| d.format).unwrap_or(""), "heic");
    }

    #[test]
    fn docx_detected_from_zip_structure() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("report.zip");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&p).unwrap());
        let o: zip::write::SimpleFileOptions = Default::default();
        z.start_file("[Content_Types].xml", o).unwrap();
        z.write_all(b"<Types/>").unwrap();
        z.start_file("word/document.xml", o).unwrap();
        z.write_all(b"<w:document/>").unwrap();
        z.finish().unwrap();
        assert_eq!(detect(&p).unwrap().format, "docx");
    }
}
