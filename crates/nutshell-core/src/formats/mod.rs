//! Static catalogue of file formats Nutshell understands.
//!
//! A *format* is a user-facing file type (PDF, DOCX, PNG, ...). Which
//! conversions exist between formats is defined separately in
//! [`crate::conversion::registry`].

pub mod detect;

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Document,
    Image,
    Spreadsheet,
    Presentation,
    Media,
}

impl Category {
    pub fn label(self) -> &'static str {
        match self {
            Category::Document => "Documents",
            Category::Image => "Images",
            Category::Spreadsheet => "Spreadsheets",
            Category::Presentation => "Presentations",
            Category::Media => "Media",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Format {
    /// Stable identifier, also the canonical output extension.
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub category: Category,
    /// All extensions (lower-case, without dot) that map to this format.
    pub extensions: &'static [&'static str],
    pub mime: &'static str,
}

macro_rules! fmt {
    ($id:literal, $label:literal, $desc:literal, $cat:ident, [$($ext:literal),*], $mime:literal) => {
        Format { id: $id, label: $label, description: $desc, category: Category::$cat, extensions: &[$($ext),*], mime: $mime }
    };
}

pub static FORMATS: &[Format] = &[
    // Documents
    fmt!("pdf", "PDF", "Portable Document Format", Document, ["pdf"], "application/pdf"),
    fmt!("docx", "DOCX", "Microsoft Word document", Document, ["docx"], "application/vnd.openxmlformats-officedocument.wordprocessingml.document"),
    fmt!("doc", "DOC", "Word 97–2003 document", Document, ["doc"], "application/msword"),
    fmt!("odt", "ODT", "OpenDocument text", Document, ["odt"], "application/vnd.oasis.opendocument.text"),
    fmt!("rtf", "RTF", "Rich Text Format", Document, ["rtf"], "application/rtf"),
    fmt!("txt", "TXT", "Plain text", Document, ["txt", "text"], "text/plain"),
    fmt!("html", "HTML", "Web page", Document, ["html", "htm"], "text/html"),
    fmt!("md", "Markdown", "Markdown text", Document, ["md", "markdown"], "text/markdown"),
    fmt!("epub", "EPUB", "E-book", Document, ["epub"], "application/epub+zip"),
    // Images
    fmt!("png", "PNG", "Lossless image", Image, ["png"], "image/png"),
    fmt!("jpg", "JPG", "JPEG photo", Image, ["jpg", "jpeg", "jpe", "jfif"], "image/jpeg"),
    fmt!("webp", "WebP", "Modern web image", Image, ["webp"], "image/webp"),
    fmt!("bmp", "BMP", "Windows bitmap", Image, ["bmp", "dib"], "image/bmp"),
    fmt!("tiff", "TIFF", "Tagged image (print/archive)", Image, ["tiff", "tif"], "image/tiff"),
    fmt!("gif", "GIF", "Graphics Interchange Format", Image, ["gif"], "image/gif"),
    fmt!("ico", "ICO", "Windows icon", Image, ["ico"], "image/vnd.microsoft.icon"),
    fmt!("svg", "SVG", "Scalable vector graphic", Image, ["svg"], "image/svg+xml"),
    fmt!("heic", "HEIC", "iPhone / HEIF photo", Image, ["heic", "heif", "hif"], "image/heic"),
    fmt!("avif", "AVIF", "AV1 image", Image, ["avif"], "image/avif"),
    // Spreadsheets & data
    fmt!("xlsx", "XLSX", "Microsoft Excel workbook", Spreadsheet, ["xlsx"], "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
    fmt!("xls", "XLS", "Excel 97–2003 workbook", Spreadsheet, ["xls"], "application/vnd.ms-excel"),
    fmt!("ods", "ODS", "OpenDocument spreadsheet", Spreadsheet, ["ods"], "application/vnd.oasis.opendocument.spreadsheet"),
    fmt!("csv", "CSV", "Comma-separated values", Spreadsheet, ["csv", "tsv"], "text/csv"),
    // Presentations
    fmt!("pptx", "PPTX", "PowerPoint presentation", Presentation, ["pptx"], "application/vnd.openxmlformats-officedocument.presentationml.presentation"),
    fmt!("ppt", "PPT", "PowerPoint 97–2003", Presentation, ["ppt"], "application/vnd.ms-powerpoint"),
    fmt!("odp", "ODP", "OpenDocument presentation", Presentation, ["odp"], "application/vnd.oasis.opendocument.presentation"),
    // Media — video
    fmt!("mp4", "MP4", "H.264 video", Media, ["mp4", "m4v"], "video/mp4"),
    fmt!("webm", "WebM", "VP9 web video", Media, ["webm"], "video/webm"),
    fmt!("mkv", "MKV", "Matroska video", Media, ["mkv"], "video/x-matroska"),
    fmt!("mov", "MOV", "QuickTime video", Media, ["mov"], "video/quicktime"),
    fmt!("avi", "AVI", "AVI video", Media, ["avi"], "video/x-msvideo"),
    // Media — audio
    fmt!("mp3", "MP3", "MP3 audio", Media, ["mp3"], "audio/mpeg"),
    fmt!("wav", "WAV", "Uncompressed audio", Media, ["wav"], "audio/wav"),
    fmt!("flac", "FLAC", "Lossless audio", Media, ["flac"], "audio/flac"),
    fmt!("ogg", "OGG", "Ogg Vorbis audio", Media, ["ogg", "oga"], "audio/ogg"),
    fmt!("opus", "Opus", "Opus audio", Media, ["opus"], "audio/opus"),
    fmt!("m4a", "M4A", "AAC audio", Media, ["m4a", "aac"], "audio/mp4"),
];

pub fn by_id(id: &str) -> Option<&'static Format> {
    FORMATS.iter().find(|f| f.id == id)
}

pub fn by_extension(ext: &str) -> Option<&'static Format> {
    let ext = ext.to_ascii_lowercase();
    FORMATS.iter().find(|f| f.extensions.contains(&ext.as_str()))
}

pub fn is_video(id: &str) -> bool {
    matches!(id, "mp4" | "webm" | "mkv" | "mov" | "avi")
}

pub fn is_audio(id: &str) -> bool {
    matches!(id, "mp3" | "wav" | "flac" | "ogg" | "opus" | "m4a")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_extensions_dont_collide() {
        let mut ids = std::collections::HashSet::new();
        let mut exts = std::collections::HashSet::new();
        for f in FORMATS {
            assert!(ids.insert(f.id), "duplicate id {}", f.id);
            for e in f.extensions {
                assert!(exts.insert(*e), "extension {e} mapped twice");
                assert_eq!(*e, e.to_ascii_lowercase());
            }
        }
    }

    #[test]
    fn extension_lookup_is_case_insensitive() {
        assert_eq!(by_extension("JPEG").unwrap().id, "jpg");
        assert_eq!(by_extension("Htm").unwrap().id, "html");
        assert!(by_extension("exe").is_none());
    }
}
