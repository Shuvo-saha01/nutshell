//! Platform-independent conversion engine.
//!
//! The pipeline for every request:
//! 1. detect each input's real format from its content;
//! 2. look up the `from → to` route in the [`registry`];
//! 3. check the route's external tools are installed;
//! 4. run the engine into a private temporary directory;
//! 5. move results next to the source (or the configured output folder) under
//!    a name that never overwrites anything unexpectedly.

pub mod engines;
pub mod error;
pub mod output;
pub mod process;
pub mod registry;
pub mod tools;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

pub use error::ConvertError;
use output::Collision;
use registry::{Engine, Op, Route};

use crate::formats::{self, detect};

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ConvertOptions {
    /// 1–100 for lossy encoders.
    pub quality: Option<u8>,
    /// Rasterisation resolution.
    pub dpi: Option<u32>,
    /// e.g. "1-3, 5". Empty/None = all pages.
    pub page_range: Option<String>,
    /// "a4" | "letter" | "legal" | "fit"
    pub page_size: Option<String>,
    /// "auto" | "portrait" | "landscape"
    pub orientation: Option<String>,
    /// "fit" | "fill" | "original"
    pub image_fit: Option<String>,
    /// Worksheet name for spreadsheet → CSV.
    pub sheet: Option<String>,
    /// Compression strength: "light" | "balanced" | "strong".
    pub level: Option<String>,
    /// Compress to at most this many bytes, per file; overrides `level`.
    pub target_size: Option<u64>,
    /// New image size: "25%" | "50%" | "75%", or the longest side in pixels.
    pub scale: Option<String>,
    /// Largest video size (short side in pixels), or "original".
    pub video_size: Option<String>,
    /// Clockwise page rotation: 90, 180 or 270 degrees.
    pub angle: Option<u16>,
}

/// How hard a compress operation tries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Light,
    Balanced,
    Strong,
}

impl ConvertOptions {
    pub fn level(&self) -> Level {
        match self.level.as_deref() {
            Some("light") => Level::Light,
            Some("strong") => Level::Strong,
            _ => Level::Balanced,
        }
    }
    pub fn quality(&self) -> u8 {
        self.quality.unwrap_or(90).clamp(1, 100)
    }
    pub fn dpi(&self) -> u32 {
        self.dpi.unwrap_or(150).clamp(36, 1200)
    }
}

/// A size in the decimal units used for target sizes (1 MB = 1,000,000
/// bytes), so "at most 2 MB" holds however the size is later displayed.
pub fn decimal_size(bytes: u64) -> String {
    match bytes {
        0..1_000 => format!("{bytes} B"),
        1_000..1_000_000 => format!("{:.0} KB", bytes as f64 / 1e3),
        _ => format!("{:.2} MB", bytes as f64 / 1e6),
    }
}

/// Fail early when the file is already within the requested size.
pub(crate) fn check_above_target(input: &Path, target: u64) -> Result<(), ConvertError> {
    let len = std::fs::metadata(input)?.len();
    if len <= target {
        return Err(ConvertError::NotSmaller(format!(
            "This file is {}, already within {}.",
            decimal_size(len),
            decimal_size(target)
        )));
    }
    Ok(())
}

/// The target can't be met; `smallest` is the best that was reached.
pub(crate) fn target_unreachable(target: u64, smallest: u64) -> ConvertError {
    ConvertError::NotSmaller(format!(
        "Couldn't get this file down to {}. The smallest Nutshell reached is about {}.",
        decimal_size(target),
        decimal_size(smallest)
    ))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    /// 0.0–1.0, or None when the engine can't report progress.
    pub fraction: Option<f32>,
    pub stage: String,
}

pub type ProgressFn = Arc<dyn Fn(Progress) + Send + Sync>;

/// Everything an engine needs to do its work.
pub struct Ctx {
    pub cancel: CancellationToken,
    pub progress: ProgressFn,
    /// Private scratch directory, deleted when the job ends.
    pub work: PathBuf,
}

impl Ctx {
    pub fn report(&self, fraction: Option<f32>, stage: impl Into<String>) {
        (self.progress)(Progress { fraction, stage: stage.into() });
    }
    pub fn check(&self) -> Result<(), ConvertError> {
        if self.cancel.is_cancelled() {
            Err(ConvertError::Cancelled)
        } else {
            Ok(())
        }
    }
    /// Fresh empty subdirectory of the work dir.
    pub fn subdir(&self, name: &str) -> Result<PathBuf, ConvertError> {
        let p = self.work.join(name);
        std::fs::create_dir_all(&p)?;
        Ok(p)
    }
}

/// A file an engine produced, before it is placed at its final location.
#[derive(Debug)]
pub struct Produced {
    pub path: PathBuf,
    /// Appended to the output stem, e.g. "-03" for page 3.
    pub suffix: String,
}

impl Produced {
    pub fn single(path: PathBuf) -> Vec<Produced> {
        vec![Produced { path, suffix: String::new() }]
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub inputs: Vec<PathBuf>,
    pub to: String,
    #[serde(default)]
    pub options: ConvertOptions,
    /// None = next to each source file.
    #[serde(default)]
    pub output_dir: Option<PathBuf>,
    #[serde(default)]
    pub collision: Collision,
    /// Merge all inputs into one output (image → PDF only).
    #[serde(default)]
    pub combine: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemResult {
    pub input: PathBuf,
    pub from: Option<String>,
    pub outputs: Vec<PathBuf>,
    /// Folder that holds multi-file output, if one was created.
    pub folder: Option<PathBuf>,
    pub error: Option<error::ErrorInfo>,
}

/// Information about one input file, shown in the conversion panel.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileInfo {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    pub format: Option<String>,
    pub mismatch: bool,
    pub declared: Option<String>,
    pub error: Option<String>,
}

pub fn inspect(path: &Path) -> FileInfo {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let meta = std::fs::metadata(path);
    let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
    let base = FileInfo { path: path.to_path_buf(), name, size, format: None, mismatch: false, declared: None, error: None };
    match meta {
        Err(_) => return FileInfo { error: Some("This file no longer exists.".into()), ..base },
        Ok(m) if m.is_dir() => return FileInfo { error: Some("Folders can't be converted.".into()), ..base },
        Ok(m) if !m.is_file() => return FileInfo { error: Some("This isn't a regular file.".into()), ..base },
        _ => {}
    }
    match detect::detect(path) {
        Ok(d) => FileInfo {
            format: Some(d.format.to_string()),
            mismatch: d.mismatch,
            declared: d.declared.map(str::to_string),
            ..base
        },
        Err(e) => FileInfo { error: Some(capitalize(&e.to_string())), ..base },
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str() + ".",
        None => String::new(),
    }
}

fn validate_input(path: &Path) -> Result<&'static str, ConvertError> {
    if !path.is_absolute() {
        return Err(ConvertError::InvalidInput("File paths must be absolute.".into()));
    }
    let meta = std::fs::metadata(path)
        .map_err(|_| ConvertError::InvalidInput("This file no longer exists.".into()))?;
    if !meta.is_file() {
        return Err(ConvertError::InvalidInput("Only regular files can be converted.".into()));
    }
    let d = detect::detect(path).map_err(|e| ConvertError::InvalidInput(capitalize(&e.to_string())))?;
    Ok(d.format)
}

fn route_for(from: &str, to: &str) -> Result<&'static Route, ConvertError> {
    let from_label = formats::by_id(from).map(|f| f.label).unwrap_or(from);
    let route = registry::find(from, to).ok_or_else(|| match Op::from_id(to) {
        Some(op) => ConvertError::Unsupported { from: from_label.to_string(), to: op.label().to_lowercase() },
        None => ConvertError::Unsupported { from: from_label.to_string(), to: registry::target_label(to).to_string() },
    })?;
    if let Some(tool) = tools::missing_for(route.requires()) {
        return Err(ConvertError::MissingTool(tool));
    }
    Ok(route)
}

fn output_stem(input: &Path) -> String {
    input.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "converted".into())
}

fn destination(req: &Request, input: &Path) -> PathBuf {
    req.output_dir
        .clone()
        .unwrap_or_else(|| input.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("/")))
}

async fn run_engine(ctx: &Ctx, route: &Route, input: &Path, opts: &ConvertOptions) -> Result<Vec<Produced>, ConvertError> {
    use engines::*;
    match route.engine {
        Engine::Office => office::convert(ctx, input, route.from, route.to).await,
        Engine::OfficeThenRaster => {
            let pdf = office::convert(ctx, input, route.from, "pdf").await?;
            let pdf = &pdf[0].path;
            poppler::rasterize(ctx, pdf, route.to, opts).await
        }
        Engine::PdfRaster => poppler::rasterize(ctx, input, route.to, opts).await,
        Engine::PdfText => poppler::to_text(ctx, input).await,
        Engine::PdfHtml => poppler::to_html(ctx, input).await,
        Engine::Image => image::convert(ctx, input, route.to, opts).await,
        Engine::ImageToPdf => pdf_writer::images_to_pdf(ctx, &[input.to_path_buf()], opts).await,
        Engine::Svg => svg::convert(ctx, input, route.to, opts).await,
        Engine::Sheet => sheet::convert(ctx, input, route.from, route.to, opts).await,
        Engine::Markdown => markdown::convert(ctx, input, route.to).await,
        Engine::Media => media::convert(ctx, input, route.from, route.to).await,
        Engine::Heif => heif::convert(ctx, input, route.to, opts).await,
        Engine::HeifToPdf => {
            let png = heif::decode_to_png(ctx, input, "decoded").await?;
            pdf_writer::images_to_pdf(ctx, &[png], opts).await
        }
        Engine::ImageResize => image::resize(ctx, input, route.from, opts).await,
        Engine::ImageCompress => image::compress(ctx, input, route.from, opts).await,
        Engine::PdfCompress => ghostscript::compress(ctx, input, opts).await,
        Engine::PdfMerge => Err(ConvertError::InvalidInput("Select two or more PDFs to merge them.".into())),
        Engine::PdfSplit => pdf_tools::split(ctx, input, opts).await,
        Engine::PdfExtract => pdf_tools::extract(ctx, input, opts).await,
        Engine::PdfRotate => pdf_tools::rotate(ctx, input, opts).await,
        Engine::MediaCompress => media::compress(ctx, input, route.from, opts).await,
    }
}

/// Base name of a route's output: operations add a suffix ("-compressed")
/// so the result never takes the source's name.
fn route_stem(input: &Path, route: &Route) -> String {
    format!("{}{}", output_stem(input), route.op.map(Op::suffix).unwrap_or(""))
}

/// Name of the folder that holds a multi-file result: "report PNG", "report pages".
fn folder_word(route: &Route) -> String {
    match route.op {
        Some(_) => "pages".into(),
        None => route.to.to_uppercase(),
    }
}

/// Move produced files to their destination. Multi-file results go into a
/// new folder named after the source so they don't scatter across the
/// user's directory.
fn place_all(
    produced: Vec<Produced>,
    dir: &Path,
    stem: &str,
    to: &str,
    folder: &str,
    collision: Collision,
    source: &Path,
) -> Result<(Vec<PathBuf>, Option<PathBuf>), ConvertError> {
    if !dir.is_dir() {
        return Err(ConvertError::NotWritable(dir.display().to_string()));
    }
    let ext = formats::by_id(to).map(|f| f.id).unwrap_or(to);
    if produced.len() == 1 {
        let p = &produced[0];
        let out = output::place(&p.path, dir, &format!("{stem}{}", p.suffix), ext, collision, source)?;
        return Ok((vec![out], None));
    }
    let folder = output::reserve_dir(dir, &format!("{} {folder}", output::sanitize_stem(stem)))?;
    let mut outs = Vec::with_capacity(produced.len());
    for p in produced {
        outs.push(output::place(&p.path, &folder, &format!("{stem}{}", p.suffix), ext, Collision::KeepBoth, source)?);
    }
    Ok((outs, Some(folder)))
}

/// Root directory for job scratch space.
pub fn scratch_root() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join(crate::branding::DATA_DIR_NAME).join("jobs")
}

/// Remove scratch directories left behind by a crash. Only touches our own
/// `job-*` directories older than an hour.
pub fn sweep_scratch() {
    let root = scratch_root();
    let Ok(entries) = std::fs::read_dir(&root) else { return };
    for e in entries.flatten() {
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .map(|t| t.elapsed().map(|d| d.as_secs() > 3600).unwrap_or(false))
            .unwrap_or(false);
        if old && e.file_name().to_string_lossy().starts_with("job-") {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

fn new_workdir() -> Result<tempfile::TempDir, ConvertError> {
    let root = scratch_root();
    std::fs::create_dir_all(&root)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700));
    }
    Ok(tempfile::Builder::new().prefix("job-").tempdir_in(root)?)
}

/// Overall progress of a batch: finished items plus the running one's share.
struct Tracker {
    n: usize,
    done: AtomicUsize,
    progress: ProgressFn,
}

impl Tracker {
    fn finished(&self) -> usize {
        self.done.load(Ordering::SeqCst)
    }
    fn complete_one(&self, stage: &str) {
        let d = self.done.fetch_add(1, Ordering::SeqCst) + 1;
        if self.n > 1 {
            (self.progress)(Progress { fraction: Some(d as f32 / self.n as f32), stage: format!("{stage} ({d} of {})", self.n) });
        }
    }
    /// Progress callback for one item running on its own.
    fn scoped(self: &Arc<Self>, input: &Path) -> ProgressFn {
        let t = self.clone();
        let name = input.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        Arc::new(move |p: Progress| {
            let n = t.n;
            let base = t.finished();
            let stage = if n > 1 { format!("{} ({}/{n}) — {}", p.stage, (base + 1).min(n), name) } else { p.stage };
            (t.progress)(Progress { fraction: p.fraction.map(|f| (base as f32 + f) / n as f32), stage });
        })
    }
}

/// Files converted at once by the built-in engines.
fn parallelism() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(1, 4)
}

fn failure(input: &Path, e: ConvertError) -> ItemResult {
    if !matches!(e, ConvertError::Cancelled) {
        log::warn!("conversion failed: {} ({})", e.code(), e.detail().unwrap_or(""));
    }
    ItemResult { input: input.to_path_buf(), from: None, outputs: vec![], folder: None, error: Some((&e).into()) }
}

/// Execute a whole request. Each input is converted independently, so one
/// bad file doesn't prevent the others from converting.
///
/// Batches go faster than one file after another: files LibreOffice
/// converts the same way share one LibreOffice run (it takes seconds to
/// start), and the built-in image engines use several cores.
pub async fn execute(req: Request, cancel: CancellationToken, progress: ProgressFn) -> Vec<ItemResult> {
    if req.inputs.is_empty() {
        return vec![];
    }
    let n = req.inputs.len();

    // Several inputs, one output: merged PDFs, or images combined into a PDF.
    if req.to == Op::Merge.id() || (req.combine && req.to == "pdf" && n > 1) {
        return vec![execute_combined(&req, cancel, progress).await];
    }

    let req = Arc::new(req);
    let tracker = Arc::new(Tracker { n, done: AtomicUsize::new(0), progress });
    let mut results: Vec<Option<ItemResult>> = vec![None; n];

    // What each input is and which route converts it (cheap: reads headers).
    let plans: Vec<Result<(&'static str, &'static Route), ConvertError>> = req
        .inputs
        .iter()
        .map(|i| validate_input(i).and_then(|from| route_for(from, &req.to).map(|r| (from, r))))
        .collect();
    for (i, plan) in plans.iter().enumerate() {
        if let Err(e) = plan {
            results[i] = Some(failure(&req.inputs[i], clone_error(e)));
            tracker.complete_one("Checked");
        }
    }

    // 1. LibreOffice batches.
    let mut groups: HashMap<(&str, &str), Vec<usize>> = HashMap::new();
    for (i, plan) in plans.iter().enumerate() {
        if let Ok((_, r)) = plan {
            if r.engine == Engine::Office && engines::office::batchable(r.from) {
                groups.entry((r.from, r.to)).or_default().push(i);
            }
        }
    }
    let mut groups: Vec<Vec<usize>> = groups.into_values().filter(|g| g.len() > 1).collect();
    groups.sort();
    for group in groups {
        for chunk in engines::office::unique_stem_chunks(&req.inputs, &group) {
            if cancel.is_cancelled() {
                break;
            }
            let route = plans[chunk[0]].as_ref().map(|p| p.1).expect("planned");
            batch_office(&req, &chunk, route, &cancel, &tracker, &mut results).await;
        }
    }

    // 2. Built-in engines, several files at once.
    let parallel: Vec<usize> = (0..n)
        .filter(|&i| results[i].is_none() && plans[i].as_ref().is_ok_and(|(_, r)| r.engine.parallel()))
        .collect();
    if parallel.len() > 1 {
        let sem = Arc::new(tokio::sync::Semaphore::new(parallelism()));
        let mut set = tokio::task::JoinSet::new();
        for &i in &parallel {
            let (req, cancel, tracker, sem) = (req.clone(), cancel.clone(), tracker.clone(), sem.clone());
            let (from, route) = *plans[i].as_ref().expect("planned");
            set.spawn(async move {
                let _permit = sem.acquire().await;
                if cancel.is_cancelled() {
                    return (i, None);
                }
                let input = req.inputs[i].clone();
                let quiet: ProgressFn = Arc::new(|_| {});
                let res = convert_planned(&req, &input, from, route, cancel, quiet).await;
                tracker.complete_one("Converted");
                (i, Some(res))
            });
        }
        while let Some(joined) = set.join_next().await {
            if let Ok((i, Some(res))) = joined {
                results[i] = Some(item_result(&req.inputs[i], res));
            }
        }
    }

    // 3. Everything else, one after another.
    for i in 0..n {
        if results[i].is_some() || plans[i].is_err() || parallel.contains(&i) && parallel.len() > 1 {
            continue;
        }
        if cancel.is_cancelled() {
            break;
        }
        let (from, route) = *plans[i].as_ref().expect("planned");
        let input = &req.inputs[i];
        let res = convert_planned(&req, input, from, route, cancel.clone(), tracker.scoped(input)).await;
        tracker.complete_one("Converted");
        let stop = matches!(res, Err(ConvertError::Cancelled));
        results[i] = Some(item_result(input, res));
        if stop {
            break;
        }
    }

    results.into_iter().flatten().collect()
}

/// ConvertError isn't Clone (it can hold I/O errors); planning errors are
/// all simple variants.
fn clone_error(e: &ConvertError) -> ConvertError {
    match e {
        ConvertError::MissingTool(t) => ConvertError::MissingTool(*t),
        ConvertError::Unsupported { from, to } => ConvertError::Unsupported { from: from.clone(), to: to.clone() },
        other => ConvertError::InvalidInput(other.to_string()),
    }
}

type Converted = (String, Vec<PathBuf>, Option<PathBuf>);

fn item_result(input: &Path, res: Result<Converted, ConvertError>) -> ItemResult {
    match res {
        Ok((from, outputs, folder)) => ItemResult { input: input.to_path_buf(), from: Some(from), outputs, folder, error: None },
        Err(e) => failure(input, e),
    }
}

/// Convert several files with one LibreOffice run; any file it didn't
/// convert is retried on its own (which also gives its precise error).
async fn batch_office(
    req: &Arc<Request>,
    chunk: &[usize],
    route: &'static Route,
    cancel: &CancellationToken,
    tracker: &Arc<Tracker>,
    results: &mut [Option<ItemResult>],
) {
    let inputs: Vec<PathBuf> = chunk.iter().map(|&i| req.inputs[i].clone()).collect();
    let work = match new_workdir() {
        Ok(w) => w,
        Err(_) => return, // left for the one-by-one pass
    };
    // convert_many reports progress through its own chunk (0–1).
    let t = tracker.clone();
    let base = tracker.finished() as f32;
    let (len, total) = (chunk.len() as f32, tracker.n as f32);
    let progress: ProgressFn =
        Arc::new(move |p: Progress| (t.progress)(Progress { fraction: p.fraction.map(|f| (base + f * len) / total), stage: p.stage }));
    let ctx = Ctx { cancel: cancel.clone(), progress, work: work.path().to_path_buf() };
    let produced = match engines::office::convert_many(&ctx, &inputs, route.from, route.to).await {
        Ok(p) => p,
        Err(ConvertError::Cancelled) => return,
        Err(e) => {
            log::info!("LibreOffice batch failed ({}); converting one by one", e.code());
            return;
        }
    };
    for (k, &i) in chunk.iter().enumerate() {
        let Some(path) = produced[k].clone() else { continue };
        let input = &req.inputs[i];
        let dir = destination(req, input);
        let placed = place_all(
            vec![Produced { path, suffix: String::new() }],
            &dir,
            &route_stem(input, route),
            route.to,
            &folder_word(route),
            req.collision,
            input,
        );
        results[i] = Some(item_result(input, placed.map(|(outs, folder)| (route.from.to_string(), outs, folder))));
        tracker.complete_one("Converted");
    }
}

async fn convert_planned(
    req: &Request,
    input: &Path,
    from: &'static str,
    route: &'static Route,
    cancel: CancellationToken,
    progress: ProgressFn,
) -> Result<Converted, ConvertError> {
    let work = new_workdir()?;
    let ctx = Ctx { cancel, progress, work: work.path().to_path_buf() };
    ctx.report(Some(0.0), "Preparing");
    let produced = run_engine(&ctx, route, input, &req.options).await?;
    ctx.check()?;
    if produced.is_empty() {
        return Err(ConvertError::engine("The converter produced no output.", "empty output"));
    }
    ctx.report(Some(0.98), "Saving");
    let dir = destination(req, input);
    let (outs, folder) = place_all(produced, &dir, &route_stem(input, route), route.to, &folder_word(route), req.collision, input)?;
    ctx.report(Some(1.0), "Done");
    Ok((from.to_string(), outs, folder))
    // `work` dropped here → scratch directory removed
}

/// Order for merging: by file name, numbers compared by value ("page 2"
/// before "page 10").
pub fn natural_order(paths: &mut [PathBuf]) {
    fn key(p: &Path) -> Vec<(String, u64)> {
        let name = p.file_name().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        let mut parts = vec![];
        let mut text = String::new();
        let mut num = String::new();
        for c in name.chars() {
            if c.is_ascii_digit() {
                num.push(c);
            } else {
                if !num.is_empty() {
                    parts.push((std::mem::take(&mut text), num.parse().unwrap_or(u64::MAX)));
                    num.clear();
                }
                text.push(c);
            }
        }
        parts.push((text, num.parse().unwrap_or(0)));
        parts
    }
    paths.sort_by_cached_key(|p| key(p));
}

async fn execute_combined(req: &Request, cancel: CancellationToken, progress: ProgressFn) -> ItemResult {
    let merge = req.to == Op::Merge.id();
    let mut inputs = req.inputs.clone();
    if merge {
        natural_order(&mut inputs);
    }
    let first = inputs[0].clone();
    let res: Result<_, ConvertError> = async {
        if merge && inputs.len() < 2 {
            return Err(ConvertError::InvalidInput("Select two or more PDFs to merge them.".into()));
        }
        let mut froms = Vec::with_capacity(inputs.len());
        for input in &inputs {
            let from = validate_input(input)?;
            let route = if merge { route_for(from, Op::Merge.id())? } else { route_for(from, "pdf")? };
            if !merge && !route.can_combine {
                return Err(ConvertError::InvalidInput("Only images can be combined into a single PDF.".into()));
            }
            froms.push(from);
        }
        let work = new_workdir()?;
        let ctx = Ctx { cancel, progress, work: work.path().to_path_buf() };
        let produced = if merge {
            engines::pdf_tools::merge(&ctx, &inputs).await?
        } else {
            // HEIC/AVIF photos are decoded first.
            let mut paths = Vec::with_capacity(inputs.len());
            for (i, (input, from)) in inputs.iter().zip(&froms).enumerate() {
                if registry::find(from, "pdf").is_some_and(|r| r.engine == Engine::HeifToPdf) {
                    ctx.report(None, format!("Decoding photo {} of {}", i + 1, inputs.len()));
                    paths.push(engines::heif::decode_to_png(&ctx, input, &format!("photo-{i}")).await?);
                } else {
                    paths.push(input.clone());
                }
            }
            engines::pdf_writer::images_to_pdf(&ctx, &paths, &req.options).await?
        };
        let dir = destination(req, &first);
        let stem = if merge { format!("{}{}", output_stem(&first), Op::Merge.suffix()) } else { output_stem(&first) };
        let (outs, folder) = place_all(produced, &dir, &stem, "pdf", "PDF", req.collision, &first)?;
        ctx.report(Some(1.0), "Done");
        Ok((outs, folder))
    }
    .await;
    match res {
        Ok((outputs, folder)) => {
            ItemResult { input: first, from: Some(if merge { "pdf" } else { "images" }.into()), outputs, folder, error: None }
        }
        Err(e) => failure(&first, e),
    }
}

/// Where a single-file result for `input` would be saved: folder, name and
/// extension, following the route the input's real format takes.
fn planned_name(req: &Request, input: &Path) -> (PathBuf, String, String) {
    let dir = destination(req, input);
    let route = detect::detect(input).ok().and_then(|d| registry::find(d.format, &req.to));
    match route {
        Some(r) => (dir, route_stem(input, r), r.to.to_string()),
        None => (dir, output_stem(input), req.to.clone()),
    }
}

/// Targets that would be overwritten if the request ran with
/// [`Collision::Overwrite`] — used to ask the user first.
pub fn conflicts(req: &Request) -> Vec<PathBuf> {
    if req.to == Op::Merge.id() {
        let mut inputs = req.inputs.clone();
        natural_order(&mut inputs);
        return inputs
            .first()
            .and_then(|first| {
                let stem = format!("{}{}", output_stem(first), Op::Merge.suffix());
                output::existing_target(&destination(req, first), &stem, "pdf")
            })
            .into_iter()
            .collect();
    }
    req.inputs
        .iter()
        .filter_map(|i| {
            let (dir, stem, ext) = planned_name(req, i);
            output::existing_target(&dir, &stem, &ext).filter(|p| !output::same_file(p, i))
        })
        .collect()
}

/// Output options offered for a given input format.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetInfo {
    pub id: &'static str,
    /// Set for operations (compress, resize…) rather than formats.
    pub op: Option<Op>,
    /// Fewest files the target needs (merging needs two).
    pub min_inputs: usize,
    pub label: &'static str,
    pub description: &'static str,
    pub category: formats::Category,
    pub engine: &'static str,
    pub lossy: bool,
    pub multi_output: bool,
    pub can_combine: bool,
    pub options: Vec<registry::RouteOption>,
    pub note: Option<&'static str>,
    pub available: bool,
    pub missing_tool: Option<&'static str>,
}

pub fn targets(from: &str) -> Vec<TargetInfo> {
    registry::targets_for(from)
        .filter_map(|r| {
            let f = formats::by_id(r.to)?;
            let missing = tools::missing_for(r.requires());
            Some(TargetInfo {
                id: r.id,
                op: r.op,
                min_inputs: r.min_inputs,
                label: r.label(),
                description: r.op.map(Op::description).unwrap_or(f.description),
                category: f.category,
                engine: r.engine.label(),
                lossy: r.lossy,
                multi_output: r.multi_output,
                can_combine: r.can_combine,
                options: r.options.clone(),
                note: r.note,
                available: missing.is_none(),
                missing_tool: missing.map(|t| t.name()),
            })
        })
        .collect()
}
