//! The conversion registry: every supported `input → output` route, which
//! engine performs it, what external tools it needs, and its caveats.
//!
//! Routes are only listed here once they are implemented and covered by the
//! integration tests in `tests/conversions.rs`.

use once_cell::sync::Lazy;
use serde::Serialize;

use crate::formats::{self, Category};

/// External programs a conversion may depend on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Tool {
    LibreOffice,
    Poppler,
    Ffmpeg,
}

impl Tool {
    pub const ALL: [Tool; 3] = [Tool::LibreOffice, Tool::Poppler, Tool::Ffmpeg];

    pub fn name(self) -> &'static str {
        match self {
            Tool::LibreOffice => "LibreOffice",
            Tool::Poppler => "Poppler utilities",
            Tool::Ffmpeg => "FFmpeg",
        }
    }

    /// Executables that must all be on PATH.
    pub fn binaries(self) -> &'static [&'static str] {
        match self {
            Tool::LibreOffice => &["soffice"],
            Tool::Poppler => &["pdftoppm", "pdftotext", "pdftohtml", "pdfinfo"],
            Tool::Ffmpeg => &["ffmpeg", "ffprobe"],
        }
    }

    /// Debian/Ubuntu packages that provide the tool.
    pub fn apt_packages(self) -> &'static [&'static str] {
        match self {
            Tool::LibreOffice => &["libreoffice-writer", "libreoffice-calc", "libreoffice-impress", "libreoffice-draw"],
            Tool::Poppler => &["poppler-utils"],
            Tool::Ffmpeg => &["ffmpeg"],
        }
    }

    pub fn dnf_packages(self) -> &'static [&'static str] {
        match self {
            Tool::LibreOffice => &["libreoffice-writer", "libreoffice-calc", "libreoffice-impress", "libreoffice-draw"],
            Tool::Poppler => &["poppler-utils"],
            Tool::Ffmpeg => &["ffmpeg-free"],
        }
    }

    pub fn pacman_packages(self) -> &'static [&'static str] {
        match self {
            Tool::LibreOffice => &["libreoffice-fresh"],
            Tool::Poppler => &["poppler"],
            Tool::Ffmpeg => &["ffmpeg"],
        }
    }

    /// winget package id (Windows).
    pub fn winget_id(self) -> &'static str {
        match self {
            Tool::LibreOffice => "TheDocumentFoundation.LibreOffice",
            Tool::Poppler => "oschwartz10612.Poppler",
            Tool::Ffmpeg => "Gyan.FFmpeg",
        }
    }
}

/// How a conversion is carried out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Engine {
    /// LibreOffice headless `--convert-to`.
    Office,
    /// LibreOffice to PDF, then Poppler renders pages to images.
    OfficeThenRaster,
    /// Poppler `pdftoppm` page rendering.
    PdfRaster,
    /// Poppler `pdftotext`.
    PdfText,
    /// Poppler `pdftohtml`.
    PdfHtml,
    /// Built-in raster image transcoder.
    Image,
    /// Built-in image → PDF writer.
    ImageToPdf,
    /// Built-in SVG renderer (resvg).
    Svg,
    /// Built-in spreadsheet reader/writer (calamine / rust_xlsxwriter).
    Sheet,
    /// Built-in Markdown renderer, optionally followed by LibreOffice.
    Markdown,
    /// FFmpeg transcoding.
    Media,
}

impl Engine {
    pub fn requires(self, to: &str) -> &'static [Tool] {
        match self {
            Engine::Office => &[Tool::LibreOffice],
            Engine::OfficeThenRaster => &[Tool::LibreOffice, Tool::Poppler],
            Engine::PdfRaster | Engine::PdfText | Engine::PdfHtml => &[Tool::Poppler],
            Engine::Image | Engine::ImageToPdf | Engine::Svg | Engine::Sheet => &[],
            Engine::Markdown => {
                if to == "html" {
                    &[]
                } else {
                    &[Tool::LibreOffice]
                }
            }
            Engine::Media => &[Tool::Ffmpeg],
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Engine::Office => "LibreOffice",
            Engine::OfficeThenRaster => "LibreOffice + Poppler",
            Engine::PdfRaster | Engine::PdfText | Engine::PdfHtml => "Poppler",
            Engine::Image | Engine::ImageToPdf => "Built-in image engine",
            Engine::Svg => "Built-in SVG renderer",
            Engine::Sheet => "Built-in spreadsheet engine",
            Engine::Markdown => "Built-in Markdown renderer",
            Engine::Media => "FFmpeg",
        }
    }
}

/// User-adjustable options a route accepts. The UI renders a control for each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RouteOption {
    /// Page range selection for multi-page sources.
    PageRange,
    /// Render resolution (DPI) when rasterising.
    Resolution,
    /// Lossy encoder quality (JPG/WebP).
    Quality,
    /// Page size / orientation / fit when placing images on PDF pages.
    PageLayout,
    /// Which worksheet to export (spreadsheet → CSV).
    Sheet,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Route {
    pub from: &'static str,
    pub to: &'static str,
    pub engine: Engine,
    pub lossy: bool,
    /// May produce more than one output file (e.g. one image per page).
    pub multi_output: bool,
    /// Several inputs of this type can be merged into one output.
    pub can_combine: bool,
    pub options: Vec<RouteOption>,
    /// Known limitations, shown to the user before converting.
    pub note: Option<&'static str>,
}

const RASTER: &[&str] = &["png", "jpg", "webp", "bmp", "tiff", "gif", "ico"];
const LOSSY_IMAGE: &[&str] = &["jpg", "webp"];
const WRITER_IN: &[&str] = &["docx", "doc", "odt", "rtf", "txt", "html"];
const WRITER_OUT: &[&str] = &["pdf", "docx", "doc", "odt", "rtf", "txt", "html", "epub"];
const SHEET_IN: &[&str] = &["xlsx", "xls", "ods", "csv"];
const SHEET_OUT: &[&str] = &["xlsx", "xls", "ods", "csv", "pdf", "html"];
const SLIDES_IN: &[&str] = &["pptx", "ppt", "odp"];
const VIDEO: &[&str] = &["mp4", "webm", "mkv", "mov", "avi"];
const AUDIO: &[&str] = &["mp3", "wav", "flac", "ogg", "opus", "m4a"];

fn route(from: &'static str, to: &'static str, engine: Engine) -> Route {
    Route {
        from,
        to,
        engine,
        lossy: false,
        multi_output: false,
        can_combine: false,
        options: vec![],
        note: None,
    }
}

impl Route {
    fn lossy(mut self) -> Self {
        self.lossy = true;
        self
    }
    fn note(mut self, n: &'static str) -> Self {
        self.note = Some(n);
        self
    }
    fn opts(mut self, o: &[RouteOption]) -> Self {
        self.options.extend_from_slice(o);
        self
    }
    fn multi(mut self) -> Self {
        self.multi_output = true;
        self
    }
    fn combine(mut self) -> Self {
        self.can_combine = true;
        self
    }
    pub fn requires(&self) -> &'static [Tool] {
        self.engine.requires(self.to)
    }
}

fn build() -> Vec<Route> {
    use Engine::*;
    use RouteOption::{PageLayout, PageRange, Quality, Resolution};
    let mut r = Vec::new();

    // ---- Word processing documents (LibreOffice Writer)
    for &from in WRITER_IN {
        for &to in WRITER_OUT {
            if from == to {
                continue;
            }
            let mut rt = route(from, to, Office);
            if to == "txt" {
                rt = rt.lossy().note("Only the text is kept; formatting, images and tables are removed.");
            } else if from == "txt" {
                // plain text has no formatting to lose
            } else if to == "html" {
                rt = rt.note("Page layout is approximated with HTML and CSS.");
            } else if to == "doc" || to == "rtf" {
                rt = rt.note("Older formats may not keep every modern formatting feature.");
            }
            r.push(rt);
        }
    }

    // ---- Markdown
    for to in ["html", "pdf", "docx", "odt"] {
        r.push(route("md", to, Markdown));
    }

    // ---- PDF sources
    r.push(route("pdf", "docx", Office).lossy().note(
        "PDF is a print format. Text and images are recovered, but complex layouts, columns and fonts may not match the original.",
    ));
    r.push(route("pdf", "odt", Office).lossy().note(
        "PDF is a print format. Text and images are recovered, but complex layouts, columns and fonts may not match the original.",
    ));
    r.push(route("pdf", "txt", PdfText).lossy().note("Only the text layer is extracted. Scanned PDFs without a text layer produce empty output."));
    r.push(route("pdf", "html", PdfHtml).lossy().note("Produces a single HTML page with positioned text; images are saved next to it."));
    for to in ["png", "jpg", "webp", "tiff"] {
        let mut rt = route("pdf", to, PdfRaster).multi().opts(&[PageRange, Resolution]);
        if LOSSY_IMAGE.contains(&to) {
            rt = rt.lossy().opts(&[Quality]);
        }
        r.push(rt.note("Each page becomes a separate image."));
    }

    // ---- Spreadsheets
    for &from in SHEET_IN {
        for &to in SHEET_OUT {
            if from == to {
                continue;
            }
            let rt = match (from, to) {
                ("csv", "xlsx") => route(from, to, Sheet),
                (_, "csv") => route(from, to, Sheet)
                    .opts(&[RouteOption::Sheet])
                    .lossy()
                    .note("CSV holds a single sheet of values; formulas, formatting and charts are not kept."),
                (_, "xls") => route(from, to, Office).note("XLS is limited to 65,536 rows and 256 columns."),
                (_, "pdf") => route(from, to, Office).note("Each sheet is printed using its page setup; wide sheets may span several pages."),
                (_, "html") => route(from, to, Office),
                _ => route(from, to, Office),
            };
            r.push(rt);
        }
    }

    // ---- Presentations
    for &from in SLIDES_IN {
        for to in ["pdf", "pptx", "ppt", "odp"] {
            if from == to {
                continue;
            }
            let mut rt = route(from, to, Office);
            if from != "pdf" && to == "ppt" {
                rt = rt.note("Older formats may not keep every animation or transition.");
            }
            r.push(rt);
        }
        for to in ["png", "jpg"] {
            let mut rt = route(from, to, OfficeThenRaster)
                .multi()
                .opts(&[PageRange, Resolution])
                .note("Each slide becomes a separate image. Animations are not captured.");
            if to == "jpg" {
                rt = rt.lossy().opts(&[Quality]);
            }
            r.push(rt);
        }
    }

    // ---- Raster images
    for &from in RASTER {
        for &to in RASTER {
            if from == to {
                continue;
            }
            let mut rt = route(from, to, Image);
            if LOSSY_IMAGE.contains(&to) {
                rt = rt.lossy().opts(&[Quality]);
            }
            if to == "jpg" {
                rt = rt.note("JPG has no transparency; transparent areas become white.");
            }
            if to == "ico" {
                rt = rt.note("Icons are limited to 256×256 pixels; larger images are scaled down.");
            }
            if to == "gif" {
                rt = rt.lossy().note("GIF supports at most 256 colours.");
            }
            if from == "gif" {
                rt = rt.note("Only the first frame of animated GIFs is converted.");
            }
            r.push(rt);
        }
        r.push(route(from, "pdf", ImageToPdf).opts(&[PageLayout]).combine());
    }
    for to in ["mp4", "webm"] {
        r.push(route("gif", to, Media).lossy());
    }

    // ---- SVG
    for to in ["png", "jpg", "webp", "bmp", "tiff"] {
        let mut rt = route("svg", to, Svg).opts(&[Resolution]);
        if LOSSY_IMAGE.contains(&to) {
            rt = rt.lossy().opts(&[Quality]);
        }
        r.push(rt.note("The vector drawing is rendered to pixels. Text uses fonts installed on this computer."));
    }
    r.push(route("svg", "pdf", Office).note("The drawing stays vector. Some advanced SVG filters may be simplified."));

    // ---- Video
    for &from in VIDEO {
        for &to in VIDEO {
            if from != to {
                r.push(route(from, to, Media).lossy());
            }
        }
        r.push(route(from, "gif", Media).lossy().note("GIF has no sound and only 256 colours; best for short clips."));
        for to in ["mp3", "wav", "m4a"] {
            r.push(route(from, to, Media).note("Extracts the audio track only."));
        }
    }

    // ---- Audio
    for &from in AUDIO {
        for &to in AUDIO {
            if from == to {
                continue;
            }
            let mut rt = route(from, to, Media);
            if matches!(to, "mp3" | "ogg" | "opus" | "m4a") {
                rt = rt.lossy();
            }
            r.push(rt);
        }
    }

    r
}

pub static ROUTES: Lazy<Vec<Route>> = Lazy::new(build);

pub fn find(from: &str, to: &str) -> Option<&'static Route> {
    ROUTES.iter().find(|r| r.from == from && r.to == to)
}

pub fn targets_for(from: &str) -> impl Iterator<Item = &'static Route> + '_ {
    ROUTES.iter().filter(move |r| r.from == from)
}

/// Common popular targets per source category, used for quick-pick chips.
pub fn popular_for(from: &str) -> &'static [&'static str] {
    match formats::by_id(from).map(|f| f.category) {
        Some(Category::Document) if from == "pdf" => &["docx", "png", "jpg", "txt"],
        Some(Category::Document) => &["pdf", "docx", "odt", "txt"],
        Some(Category::Image) => &["png", "jpg", "webp", "pdf"],
        Some(Category::Spreadsheet) => &["xlsx", "csv", "pdf", "ods"],
        Some(Category::Presentation) => &["pdf", "pptx", "png", "odp"],
        Some(Category::Media) if formats::is_video(from) => &["mp4", "webm", "gif", "mp3"],
        Some(Category::Media) => &["mp3", "wav", "flac", "m4a"],
        None => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_route_references_known_formats() {
        for r in ROUTES.iter() {
            assert!(formats::by_id(r.from).is_some(), "unknown from {}", r.from);
            assert!(formats::by_id(r.to).is_some(), "unknown to {}", r.to);
            assert_ne!(r.from, r.to);
        }
    }

    #[test]
    fn no_duplicate_routes() {
        let mut seen = std::collections::HashSet::new();
        for r in ROUTES.iter() {
            assert!(seen.insert((r.from, r.to)), "duplicate {}→{}", r.from, r.to);
        }
    }

    #[test]
    fn essential_routes_present() {
        let essential = [
            ("docx", "pdf"), ("doc", "pdf"), ("odt", "pdf"), ("pdf", "png"), ("pdf", "jpg"),
            ("png", "pdf"), ("jpg", "pdf"), ("webp", "png"), ("png", "webp"), ("jpg", "png"),
            ("csv", "xlsx"), ("xlsx", "csv"), ("xls", "xlsx"), ("xlsx", "pdf"), ("pptx", "pdf"),
            ("html", "pdf"), ("txt", "pdf"), ("docx", "txt"), ("pdf", "docx"),
        ];
        for (a, b) in essential {
            assert!(find(a, b).is_some(), "missing essential route {a}→{b}");
        }
    }

    #[test]
    fn no_fake_vector_output_from_raster() {
        for from in RASTER {
            assert!(find(from, "svg").is_none(), "raster → SVG would be a fake conversion");
        }
    }

    #[test]
    fn popular_targets_mostly_resolve() {
        // Popular chips are filtered against real routes at runtime; make sure
        // the lists aren't stale for the main source formats.
        for from in ["pdf", "docx", "png", "xlsx", "pptx", "mp4", "mp3"] {
            let hits = popular_for(from).iter().filter(|to| find(from, to).is_some()).count();
            assert!(hits >= 3, "popular list for {from} mostly unresolvable");
        }
    }
}
