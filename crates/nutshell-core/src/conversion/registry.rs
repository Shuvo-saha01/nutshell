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
    /// A HEIF/AVIF decoder: libheif's command-line tools, or ImageMagick.
    Heif,
    Ghostscript,
}

impl Tool {
    pub const ALL: [Tool; 5] = [Tool::LibreOffice, Tool::Poppler, Tool::Ffmpeg, Tool::Heif, Tool::Ghostscript];

    pub fn name(self) -> &'static str {
        match self {
            Tool::LibreOffice => "LibreOffice",
            Tool::Poppler => "Poppler utilities",
            Tool::Ffmpeg => "FFmpeg",
            Tool::Heif => "HEIF/AVIF decoder",
            Tool::Ghostscript => "Ghostscript",
        }
    }

    /// Alternative sets of executables; the tool is installed when every
    /// program of at least one set is found. The first complete set is used.
    pub fn alternatives(self) -> &'static [&'static [&'static str]] {
        match self {
            Tool::LibreOffice => &[&["soffice"]],
            Tool::Poppler => &[&["pdftoppm", "pdftotext", "pdftohtml", "pdfinfo"]],
            Tool::Ffmpeg => &[&["ffmpeg", "ffprobe"]],
            // libheif ≥ 1.17 calls its decoder heif-dec (heif-convert stays as
            // an alias); ImageMagick reads HEIC/AVIF through libheif too.
            // Windows has its own convert.exe, so only ImageMagick 7's magick there.
            #[cfg(windows)]
            Tool::Heif => &[&["heif-dec"], &["heif-convert"], &["magick"]],
            #[cfg(not(windows))]
            Tool::Heif => &[&["heif-dec"], &["heif-convert"], &["magick"], &["convert"]],
            #[cfg(windows)]
            Tool::Ghostscript => &[&["gswin64c"], &["gswin32c"]],
            #[cfg(not(windows))]
            Tool::Ghostscript => &[&["gs"]],
        }
    }

    /// The executables of the preferred set (used for display).
    pub fn binaries(self) -> &'static [&'static str] {
        self.alternatives()[0]
    }

    /// Debian/Ubuntu packages that provide the tool.
    pub fn apt_packages(self) -> &'static [&'static str] {
        match self {
            Tool::LibreOffice => &["libreoffice-writer", "libreoffice-calc", "libreoffice-impress", "libreoffice-draw"],
            Tool::Poppler => &["poppler-utils"],
            Tool::Ffmpeg => &["ffmpeg"],
            Tool::Heif => crate::conversion::tools::heif_apt_packages(),
            Tool::Ghostscript => &["ghostscript"],
        }
    }

    pub fn dnf_packages(self) -> &'static [&'static str] {
        match self {
            Tool::LibreOffice => &["libreoffice-writer", "libreoffice-calc", "libreoffice-impress", "libreoffice-draw"],
            Tool::Poppler => &["poppler-utils"],
            Tool::Ffmpeg => &["ffmpeg-free"],
            Tool::Heif => &["libheif-tools"],
            Tool::Ghostscript => &["ghostscript"],
        }
    }

    pub fn pacman_packages(self) -> &'static [&'static str] {
        match self {
            Tool::LibreOffice => &["libreoffice-fresh"],
            Tool::Poppler => &["poppler"],
            Tool::Ffmpeg => &["ffmpeg"],
            Tool::Heif => &["libheif"],
            Tool::Ghostscript => &["ghostscript"],
        }
    }

    /// winget package id (Windows).
    pub fn winget_id(self) -> &'static str {
        match self {
            Tool::LibreOffice => "TheDocumentFoundation.LibreOffice",
            Tool::Poppler => "oschwartz10612.Poppler",
            Tool::Ffmpeg => "Gyan.FFmpeg",
            Tool::Heif => "ImageMagick.ImageMagick",
            Tool::Ghostscript => "ArtifexSoftware.GhostScript",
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
    /// HEIC/AVIF decoded by the HEIF tool, then the built-in image encoder.
    Heif,
    /// HEIC/AVIF decoded by the HEIF tool, then the built-in PDF writer.
    HeifToPdf,
    /// Built-in: scale an image down, same format.
    ImageResize,
    /// Built-in: re-encode an image smaller, same format.
    ImageCompress,
    /// Ghostscript `pdfwrite` with downsampled images.
    PdfCompress,
    /// Built-in (lopdf): page operations on PDFs.
    PdfMerge,
    PdfSplit,
    PdfExtract,
    PdfRotate,
    /// FFmpeg: re-encode a video smaller, same container.
    MediaCompress,
}

impl Engine {
    pub fn requires(self, to: &str) -> &'static [Tool] {
        match self {
            Engine::Office => &[Tool::LibreOffice],
            Engine::OfficeThenRaster => &[Tool::LibreOffice, Tool::Poppler],
            Engine::PdfRaster | Engine::PdfText | Engine::PdfHtml => &[Tool::Poppler],
            Engine::Image | Engine::ImageToPdf | Engine::Svg | Engine::Sheet => &[],
            Engine::ImageResize | Engine::ImageCompress => &[],
            Engine::PdfMerge | Engine::PdfSplit | Engine::PdfExtract | Engine::PdfRotate => &[],
            Engine::Heif | Engine::HeifToPdf => &[Tool::Heif],
            Engine::PdfCompress => &[Tool::Ghostscript],
            Engine::MediaCompress => &[Tool::Ffmpeg],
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

    /// Runs inside Nutshell and is CPU-bound, so a batch can use several
    /// cores at once.
    pub fn parallel(self) -> bool {
        matches!(self, Engine::Image | Engine::ImageResize | Engine::ImageCompress | Engine::Svg | Engine::Heif)
    }

    pub fn label(self) -> &'static str {
        match self {
            Engine::Office => "LibreOffice",
            Engine::OfficeThenRaster => "LibreOffice + Poppler",
            Engine::PdfRaster | Engine::PdfText | Engine::PdfHtml => "Poppler",
            Engine::Image | Engine::ImageToPdf | Engine::ImageResize | Engine::ImageCompress => "Built-in image engine",
            Engine::Heif | Engine::HeifToPdf => "HEIF decoder + built-in image engine",
            Engine::PdfCompress => "Ghostscript",
            Engine::PdfMerge | Engine::PdfSplit | Engine::PdfExtract | Engine::PdfRotate => "Built-in PDF tools",
            Engine::MediaCompress => "FFmpeg",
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
    /// How hard to compress: light / balanced / strong.
    Level,
    /// A size to compress down to, instead of a level.
    TargetSize,
    /// New image size: a percentage or a longest side in pixels.
    Scale,
    /// Largest video resolution (short side).
    VideoSize,
    /// Page rotation.
    Angle,
}

/// Operations that keep the file's format: offered next to the formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Op {
    Compress,
    Resize,
    Rotate,
    Merge,
    Split,
    Extract,
}

impl Op {
    pub const ALL: [Op; 6] = [Op::Compress, Op::Resize, Op::Rotate, Op::Merge, Op::Split, Op::Extract];

    /// Target id; never the id of a format.
    pub fn id(self) -> &'static str {
        match self {
            Op::Compress => "compress",
            Op::Resize => "resize",
            Op::Rotate => "rotate",
            Op::Merge => "merge",
            Op::Split => "split",
            Op::Extract => "extract",
        }
    }

    pub fn from_id(id: &str) -> Option<Op> {
        Op::ALL.into_iter().find(|o| o.id() == id)
    }

    pub fn label(self) -> &'static str {
        match self {
            Op::Compress => "Compress",
            Op::Resize => "Resize",
            Op::Rotate => "Rotate",
            Op::Merge => "Merge",
            Op::Split => "Split",
            Op::Extract => "Extract",
        }
    }

    /// Shown next to the label in the list.
    pub fn description(self) -> &'static str {
        match self {
            Op::Compress => "Make the file smaller",
            Op::Resize => "Scale the image down",
            Op::Rotate => "Turn pages",
            Op::Merge => "Combine into one PDF",
            Op::Split => "One PDF per page",
            Op::Extract => "Chosen pages as a new PDF",
        }
    }

    /// "Compressing report.pdf"
    pub fn verb_ing(self) -> &'static str {
        match self {
            Op::Compress => "Compressing",
            Op::Resize => "Resizing",
            Op::Rotate => "Rotating",
            Op::Merge => "Merging",
            Op::Split => "Splitting",
            Op::Extract => "Extracting pages from",
        }
    }

    /// "Compressed 3 files"
    pub fn past(self) -> &'static str {
        match self {
            Op::Compress => "Compressed",
            Op::Resize => "Resized",
            Op::Rotate => "Rotated",
            Op::Merge => "Merged",
            Op::Split => "Split",
            Op::Extract => "Extracted pages from",
        }
    }

    /// Appended to the source's name so the result never replaces it.
    pub fn suffix(self) -> &'static str {
        match self {
            Op::Compress => "-compressed",
            Op::Resize => "-resized",
            Op::Rotate => "-rotated",
            Op::Merge => "-merged",
            Op::Split => "",
            Op::Extract => "-extract",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Route {
    pub from: &'static str,
    /// What the user picks: the output format's id for a conversion, or an
    /// [`Op`]'s id. Unique per source format.
    pub id: &'static str,
    /// Format of the file(s) produced.
    pub to: &'static str,
    pub op: Option<Op>,
    /// Fewest input files the route accepts (merging needs two).
    pub min_inputs: usize,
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
/// Decoded by the HEIF tool.
const HEIF_IN: &[&str] = &["heic", "avif"];
/// Raster outputs for HEIC/AVIF sources.
const HEIF_OUT: &[&str] = &["jpg", "png", "webp", "avif", "tiff", "bmp", "gif"];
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
        id: to,
        to,
        op: None,
        min_inputs: 1,
        engine,
        lossy: false,
        multi_output: false,
        can_combine: false,
        options: vec![],
        note: None,
    }
}

/// An operation that keeps the source's format.
fn op(from: &'static str, op: Op, engine: Engine) -> Route {
    Route { id: op.id(), op: Some(op), ..route(from, from, engine) }
}

impl Route {
    pub fn label(&self) -> &'static str {
        match self.op {
            Some(op) => op.label(),
            None => formats::by_id(self.to).map(|f| f.label).unwrap_or(self.to),
        }
    }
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
        r.push(route(from, "avif", Image).lossy().opts(&[Quality]).note(
            "AVIF makes much smaller files than JPG, but older apps can't open it. Encoding large images takes a few seconds.",
        ));
    }

    // ---- HEIC (iPhone photos) and AVIF sources
    for &from in HEIF_IN {
        for &to in HEIF_OUT {
            if from == to {
                continue;
            }
            let mut rt = route(from, to, Heif);
            if matches!(to, "jpg" | "webp" | "avif") {
                rt = rt.lossy().opts(&[Quality]);
            }
            if to == "gif" {
                rt = rt.lossy();
            }
            if from == "heic" {
                rt = rt.note("Only the photo itself is converted; Live Photo motion and depth data are left out.");
            }
            r.push(rt);
        }
        r.push(route(from, "pdf", HeifToPdf).opts(&[PageLayout]).combine());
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
    r.push(route("svg", "avif", Svg).opts(&[Resolution, Quality]).lossy().note("The vector drawing is rendered to pixels."));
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

    // ---- Operations that keep the format
    use RouteOption::{Angle, Level, Scale, TargetSize, VideoSize};
    for from in ["jpg", "webp", "png"] {
        let note = match from {
            "png" => "Light and Balanced keep every pixel; Strong reduces the image to 256 colours. The result is kept only if it is smaller.",
            _ => "The image is saved again at a lower quality. The result is kept only if it is smaller.",
        };
        r.push(op(from, Op::Compress, ImageCompress).opts(&[Level, TargetSize]).lossy().note(note));
    }
    for from in ["png", "jpg", "webp", "bmp", "tiff"] {
        let mut rt = op(from, Op::Resize, ImageResize).opts(&[Scale]).note("Images are only made smaller, never larger.");
        if LOSSY_IMAGE.contains(&from) {
            rt = rt.lossy();
        }
        r.push(rt);
    }
    r.push(op("pdf", Op::Compress, PdfCompress).opts(&[Level, TargetSize]).lossy().note(
        "Pictures in the PDF are scaled down and recompressed; text and drawings stay sharp. The result is kept only if it is smaller.",
    ));
    r.push(op("pdf", Op::Merge, PdfMerge).note("The PDFs are combined in order of their file names."));
    r.last_mut().unwrap().min_inputs = 2;
    r.push(op("pdf", Op::Split, PdfSplit).opts(&[PageRange]).multi().note("Each page becomes a separate PDF."));
    r.push(op("pdf", Op::Extract, PdfExtract).opts(&[PageRange]).note("The chosen pages are saved together as a new PDF."));
    r.push(op("pdf", Op::Rotate, PdfRotate).opts(&[Angle, PageRange]));
    for &from in VIDEO {
        r.push(op(from, Op::Compress, MediaCompress).opts(&[VideoSize, Level, TargetSize]).lossy().note(
            "The video is encoded again at a lower bit rate, and scaled down if you choose a smaller size.",
        ));
    }

    r
}

pub static ROUTES: Lazy<Vec<Route>> = Lazy::new(build);

/// The route a target id (format or operation) names for a source format.
pub fn find(from: &str, id: &str) -> Option<&'static Route> {
    ROUTES.iter().find(|r| r.from == from && r.id == id)
}

/// Display label for a target id: the format's label or the operation's.
pub fn target_label(id: &str) -> &str {
    Op::from_id(id).map(Op::label).or_else(|| formats::by_id(id).map(|f| f.label)).unwrap_or(id)
}

pub fn targets_for(from: &str) -> impl Iterator<Item = &'static Route> + '_ {
    ROUTES.iter().filter(move |r| r.from == from)
}

/// Common popular targets per source category, used for quick-pick chips.
pub fn popular_for(from: &str) -> &'static [&'static str] {
    match formats::by_id(from).map(|f| f.category) {
        Some(Category::Document) if from == "pdf" => &["docx", "compress", "jpg", "png", "txt"],
        Some(Category::Document) => &["pdf", "docx", "odt", "txt"],
        Some(Category::Image) if matches!(from, "heic" | "avif") => &["jpg", "png", "pdf"],
        Some(Category::Image) => &["png", "jpg", "webp", "pdf"],
        Some(Category::Spreadsheet) => &["xlsx", "csv", "pdf", "ods"],
        Some(Category::Presentation) => &["pdf", "pptx", "png", "odp"],
        Some(Category::Media) if formats::is_video(from) => &["mp4", "compress", "mp3", "gif", "webm"],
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
            match r.op {
                None => {
                    assert_ne!(r.from, r.to);
                    assert_eq!(r.id, r.to);
                }
                Some(op) => {
                    assert_eq!(r.id, op.id());
                    assert!(formats::by_id(r.id).is_none(), "operation id {} clashes with a format", r.id);
                }
            }
        }
    }

    #[test]
    fn no_duplicate_routes() {
        let mut seen = std::collections::HashSet::new();
        for r in ROUTES.iter() {
            assert!(seen.insert((r.from, r.id)), "duplicate {}→{}", r.from, r.id);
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
    fn operations_keep_the_format() {
        for r in ROUTES.iter().filter(|r| r.op.is_some()) {
            assert_eq!(r.from, r.to, "{} {}", r.from, r.id);
        }
        assert_eq!(find("pdf", "merge").unwrap().min_inputs, 2);
        assert_eq!(target_label("compress"), "Compress");
        assert_eq!(target_label("webp"), "WebP");
    }

    #[test]
    fn popular_targets_mostly_resolve() {
        // Popular chips are filtered against real routes at runtime; make sure
        // the lists aren't stale for the main source formats.
        for from in ["pdf", "docx", "png", "xlsx", "pptx", "mp4", "mp3", "heic", "avif"] {
            let hits = popular_for(from).iter().filter(|to| find(from, to).is_some()).count();
            assert!(hits >= 3, "popular list for {from} mostly unresolvable");
        }
    }
}
