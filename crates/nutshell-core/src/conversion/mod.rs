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

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

pub use error::ConvertError;
use output::Collision;
use registry::{Engine, Route};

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
}

impl ConvertOptions {
    pub fn quality(&self) -> u8 {
        self.quality.unwrap_or(90).clamp(1, 100)
    }
    pub fn dpi(&self) -> u32 {
        self.dpi.unwrap_or(150).clamp(36, 1200)
    }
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
    let route = registry::find(from, to).ok_or_else(|| ConvertError::Unsupported {
        from: formats::by_id(from).map(|f| f.label).unwrap_or(from).to_string(),
        to: formats::by_id(to).map(|f| f.label).unwrap_or(to).to_string(),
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
    let folder = output::reserve_dir(dir, &format!("{} {}", output::sanitize_stem(stem), to.to_uppercase()))?;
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

/// Execute a whole request. Each input is converted independently, so one
/// bad file doesn't prevent the others from converting.
pub async fn execute(req: Request, cancel: CancellationToken, progress: ProgressFn) -> Vec<ItemResult> {
    if req.inputs.is_empty() {
        return vec![];
    }
    let n = req.inputs.len();

    // Combined image → PDF
    if req.combine && req.to == "pdf" && n > 1 {
        return vec![execute_combined(&req, cancel, progress).await];
    }

    let mut results = Vec::with_capacity(n);
    for (i, input) in req.inputs.iter().enumerate() {
        let base = i as f32 / n as f32;
        let p2 = progress.clone();
        let name = input.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let scoped: ProgressFn = Arc::new(move |p: Progress| {
            let stage = if n > 1 { format!("{} ({}/{n}) — {}", p.stage, i + 1, name) } else { p.stage };
            p2(Progress { fraction: p.fraction.map(|f| base + f / n as f32), stage });
        });
        let res = convert_single(&req, input, cancel.clone(), scoped).await;
        let cancelled = matches!(res, Err(ConvertError::Cancelled));
        results.push(match res {
            Ok((from, outputs, folder)) => ItemResult { input: input.clone(), from: Some(from), outputs, folder, error: None },
            Err(e) => {
                log::warn!("conversion failed: {} ({})", e.code(), e.detail().unwrap_or(""));
                ItemResult { input: input.clone(), from: None, outputs: vec![], folder: None, error: Some((&e).into()) }
            }
        });
        if cancelled {
            break;
        }
    }
    results
}

async fn convert_single(
    req: &Request,
    input: &Path,
    cancel: CancellationToken,
    progress: ProgressFn,
) -> Result<(String, Vec<PathBuf>, Option<PathBuf>), ConvertError> {
    let from = validate_input(input)?;
    let route = route_for(from, &req.to)?;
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
    let (outs, folder) = place_all(produced, &dir, &output_stem(input), route.to, req.collision, input)?;
    ctx.report(Some(1.0), "Done");
    Ok((from.to_string(), outs, folder))
    // `work` dropped here → scratch directory removed
}

async fn execute_combined(req: &Request, cancel: CancellationToken, progress: ProgressFn) -> ItemResult {
    let first = req.inputs[0].clone();
    let res: Result<_, ConvertError> = async {
        for input in &req.inputs {
            let from = validate_input(input)?;
            let route = route_for(from, "pdf")?;
            if !route.can_combine {
                return Err(ConvertError::InvalidInput(
                    "Only images can be combined into a single PDF.".into(),
                ));
            }
        }
        let work = new_workdir()?;
        let ctx = Ctx { cancel, progress, work: work.path().to_path_buf() };
        let produced = engines::pdf_writer::images_to_pdf(&ctx, &req.inputs, &req.options).await?;
        let dir = destination(req, &first);
        let (outs, folder) = place_all(produced, &dir, &output_stem(&first), "pdf", req.collision, &first)?;
        ctx.report(Some(1.0), "Done");
        Ok((outs, folder))
    }
    .await;
    match res {
        Ok((outputs, folder)) => ItemResult { input: first, from: Some("images".into()), outputs, folder, error: None },
        Err(e) => ItemResult { input: first, from: None, outputs: vec![], folder: None, error: Some((&e).into()) },
    }
}

/// Targets that would be overwritten if the request ran with
/// [`Collision::Overwrite`] — used to ask the user first.
pub fn conflicts(req: &Request) -> Vec<PathBuf> {
    req.inputs
        .iter()
        .filter_map(|i| {
            let dir = destination(req, i);
            output::existing_target(&dir, &output_stem(i), &req.to).filter(|p| !output::same_file(p, i))
        })
        .collect()
}

/// Output options offered for a given input format.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetInfo {
    pub id: &'static str,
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
                id: f.id,
                label: f.label,
                description: f.description,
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
