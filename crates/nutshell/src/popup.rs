//! The conversion popup: what the global shortcut opens.
//!
//! A small frameless window: first a ring of up to three format cards around
//! the selected file plus a "More formats" dropdown; choosing a format either
//! converts straight away or, when the route has options, shows a compact
//! options panel. Progress, results and errors use the same panel.
//!
//! All state lives here in [`Session`]; the Slint `ConvertState` global only
//! mirrors it. Conversions run on the shared tokio runtime and report back to
//! the UI thread through [`crate::app::on_ui`].

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use nutshell_core::conversion::{
    self, engines,
    registry::{self, Op, RouteOption},
    ConvertOptions, Ctx, FileInfo, ItemResult, Progress, Request, TargetInfo,
};
use nutshell_core::formats::{self, Category};
use nutshell_core::history::{NewEntry, Status};
use nutshell_core::settings::Settings;
use nutshell_platform::file_icon::{self, FileIcon};
use nutshell_platform::placement::{self, Rect, Screen};
use nutshell_platform::selection::{self, Selection};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use tokio_util::sync::CancellationToken;

use crate::app::{on_ui, App};
use crate::util::{file_name, format_bytes, middle_truncate, plural, tildify};
use crate::{Chip, ConvertState, FileItem, FormatRow, ResultItem};

/// A selection older than this isn't trusted as "what the user means now"
/// unless the file manager reports it as focused.
const FRESH_SELECTION_SECS: f64 = 3600.0;

/// Direct format cards around the file; the rest go to "More formats".
const RING_CARDS: usize = 3;

/// Id of the size petal's card (never a target id).
const SIZE_CARD: &str = "size";

/// Logical size of the file icon in the middle of the ring.
const ICON_SIZE: f32 = 44.0;

#[derive(Default)]
pub struct Session {
    /// Increments on every open; async results for older sessions are dropped.
    serial: u64,
    files: Vec<FileInfo>,
    /// Common source format, or None for a mixed selection.
    from: Option<String>,
    targets: Vec<TargetInfo>,
    /// Target ids shown as ring cards, in card order.
    cards: Vec<&'static str>,
    row_ids: Vec<Option<String>>,
    row_available: Vec<bool>,
    selected: Option<String>,
    sheets: Vec<String>,
    page_count: Option<u32>,
    suggestion: Option<Selection>,
    pub job: Option<CancellationToken>,
    last_request: Option<Request>,
    results: Vec<ItemResult>,
    /// Pointer/monitor when the popup opened (None where the compositor
    /// places windows), and the selected icon's rectangle if known.
    screen: Option<Screen>,
    screen_known: bool,
    anchor: Option<Rect>,
}

fn s(v: impl Into<SharedString>) -> SharedString {
    v.into()
}

fn category_id(c: Category) -> &'static str {
    match c {
        Category::Document => "document",
        Category::Image => "image",
        Category::Spreadsheet => "spreadsheet",
        Category::Presentation => "presentation",
        Category::Media => "media",
    }
}

const CATEGORY_ORDER: [Category; 5] =
    [Category::Document, Category::Image, Category::Spreadsheet, Category::Presentation, Category::Media];

// ---------------------------------------------------------------------------
// wiring

pub fn wire(app: &Rc<App>) {
    let cs = app.popup.global::<ConvertState>();

    // The dropdown opens and closes itself (ring.slint); this only filters.
    cs.on_search_edited(|text| on_ui_now(move |app| rebuild_rows(app, &text, true)));
    cs.on_next_index(|cur, dir| crate::app::with_app(|app| next_index(&app.session.borrow(), cur, dir)).unwrap_or(-1));
    cs.on_choose(|id| on_ui_now(move |app| choose(app, &id)));
    cs.on_choose_size(|id| on_ui_now(move |app| choose_size(app, &id)));
    cs.on_convert(|| on_ui_now(convert));
    cs.on_cancel(|| {
        on_ui_now(|app| {
            if let Some(job) = &app.session.borrow().job {
                job.cancel();
            }
        })
    });
    cs.on_open_output(|| on_ui_now(|app| open_output(app, false)));
    cs.on_reveal_output(|| on_ui_now(|app| open_output(app, true)));
    cs.on_open_result(|path| {
        nutshell_platform::desktop::open(Path::new(path.as_str()));
    });
    cs.on_convert_another(|| on_ui_now(show_menu));
    cs.on_retry(|| {
        on_ui_now(|app| {
            let req = app.session.borrow().last_request.clone();
            match req {
                Some(r) => run(app, r),
                None => app.popup.global::<ConvertState>().set_phase(s("ready")),
            }
        })
    });
    cs.on_back(|| {
        on_ui_now(|app| {
            if app.session.borrow().files.is_empty() {
                hide(app);
            } else {
                show_menu(app);
            }
        })
    });
    cs.on_close(|| on_ui_now(hide));
    cs.on_choose_files(|| on_ui_now(choose_files));
    cs.on_use_suggestion(|| {
        on_ui_now(|app| {
            let files = app.session.borrow().suggestion.as_ref().map(|s| s.files.clone()).unwrap_or_default();
            open_files(app, files, "");
        })
    });
    cs.on_open_settings(|tab| {
        on_ui_now(move |app| {
            hide(app);
            crate::settings_ui::show(app, &tab, "");
        })
    });
    cs.on_options_changed(|| on_ui_now(update_footer));
    cs.on_error_action_clicked(|| {
        on_ui_now(|app| {
            hide(app);
            crate::settings_ui::show(app, "dependencies", "");
        })
    });

    app.popup.window().on_close_requested(|| {
        on_ui_now(hide);
        slint::CloseRequestResponse::KeepWindowShown
    });
    app.popup.on_geometry_changed(|| on_ui_now(place_window));
}

/// Defer to the event loop so callbacks never re-enter a borrowed session.
fn on_ui_now(f: impl FnOnce(&Rc<App>) + 'static) {
    slint::Timer::single_shot(Duration::ZERO, move || {
        crate::app::with_app(|app| f(app));
    });
}

// ---------------------------------------------------------------------------
// opening

/// The shortcut entry point: use the file manager's selection when it's
/// clearly what the user means, otherwise offer it as a suggestion.
pub fn open_from_selection(app: &Rc<App>, token: &str) {
    if app.session.borrow().job.is_some() {
        present(app, token);
        return;
    }
    let sel = selection::current_selection();
    log::info!("selection: {sel:?}");
    match sel {
        Some(sel) if sel.focused && !sel.files.is_empty() && sel.age_secs < FRESH_SELECTION_SECS * 24.0 => {
            open_files_at(app, sel.files, sel.anchor, token);
        }
        other => open_empty(app, other.filter(|s| !s.files.is_empty() && s.age_secs < FRESH_SELECTION_SECS), token),
    }
}

pub fn open_empty(app: &Rc<App>, suggestion: Option<Selection>, token: &str) {
    if app.session.borrow().job.is_some() {
        present(app, token);
        return;
    }
    let shortcut = app.settings.borrow().shortcut.clone();
    let cs = app.popup.global::<ConvertState>();
    cs.set_phase(s("empty"));
    cs.set_suggestion(match &suggestion {
        Some(sel) if sel.files.len() == 1 => s(format!("Use “{}” from {}", middle_truncate(&file_name(&sel.files[0]), 40), sel.source)),
        Some(sel) => s(format!("Use {} selected in {}", plural(sel.files.len(), "file", "files"), sel.source)),
        None => s(""),
    });
    cs.set_empty_detail(s(empty_detail(app, &shortcut)));
    {
        let mut ses = app.session.borrow_mut();
        ses.serial += 1;
        ses.files.clear();
        ses.anchor = None;
        ses.suggestion = suggestion;
    }
    present(app, token);
}

fn empty_detail(app: &Rc<App>, shortcut: &str) -> String {
    let st = selection::integration_status();
    if cfg!(target_os = "linux") && !st.active && st.file_manager_installed {
        format!("Select files in {}, then press {shortcut}. Set up the Files integration in Settings → Dependencies so Nutshell can see your selection.", st.file_manager)
    } else {
        let _ = app;
        format!("Select files in {}, then press {shortcut} — or choose files here.", if st.file_manager.is_empty() { "your file manager" } else { st.file_manager })
    }
}

pub fn open_files(app: &Rc<App>, paths: Vec<PathBuf>, token: &str) {
    open_files_at(app, paths, None, token);
}

/// Open the ring for `paths`; `anchor` is the selected icon's screen
/// rectangle when the file manager reported one.
pub fn open_files_at(app: &Rc<App>, paths: Vec<PathBuf>, anchor: Option<Rect>, token: &str) {
    if app.session.borrow().job.is_some() {
        present(app, token);
        return;
    }
    let mut seen = HashSet::new();
    let paths: Vec<PathBuf> = paths.into_iter().filter(|p| seen.insert(p.clone())).collect();
    if paths.is_empty() {
        open_empty(app, None, token);
        return;
    }

    let infos: Vec<FileInfo> = paths.iter().map(|p| conversion::inspect(p)).collect();
    let (good, bad): (Vec<FileInfo>, Vec<FileInfo>) = infos.into_iter().partition(|f| f.error.is_none() && f.format.is_some());

    let cs = app.popup.global::<ConvertState>();
    if good.is_empty() {
        let f = &bad[0];
        cs.set_error_title(s(if bad.len() == 1 {
            format!("Can't convert “{}”", middle_truncate(&f.name, 48))
        } else {
            "None of these files can be converted".to_string()
        }));
        cs.set_error_message(s(f.error.clone().unwrap_or_else(|| "Nutshell doesn't recognise this file's format.".into())));
        cs.set_error_action(s(""));
        cs.set_phase(s("error"));
        {
            let mut ses = app.session.borrow_mut();
            ses.serial += 1;
            ses.files.clear();
            ses.last_request = None;
        }
        present(app, token);
        return;
    }

    // Targets: for a mixed selection, only formats every source can reach.
    let formats_in: Vec<String> = {
        let mut v: Vec<String> = good.iter().filter_map(|f| f.format.clone()).collect();
        v.dedup();
        let set: HashSet<_> = v.iter().cloned().collect();
        let mut out: Vec<String> = set.into_iter().collect();
        out.sort();
        out
    };
    let mut targets = common_targets(&formats_in);
    // Merging needs two PDFs; offer it only when there are.
    targets.retain(|t| t.min_inputs <= good.len());
    let from = (formats_in.len() == 1).then(|| formats_in[0].clone());

    let serial = {
        let mut ses = app.session.borrow_mut();
        ses.serial += 1;
        ses.files = good.clone();
        ses.from = from.clone();
        ses.targets = targets;
        ses.selected = None;
        ses.sheets.clear();
        ses.page_count = None;
        ses.suggestion = None;
        ses.last_request = None;
        ses.results.clear();
        // An icon anchor only makes sense for exactly the file it belongs to.
        ses.anchor = anchor.filter(|_| paths.len() == 1 && good.len() == 1);
        ses.serial
    };

    // files
    cs.set_files(ModelRc::new(VecModel::from(
        good.iter()
            .map(|f| {
                let fmt = f.format.as_deref().unwrap_or("");
                FileItem {
                    name: s(f.name.clone()),
                    path: s(f.path.display().to_string()),
                    format: s(fmt.to_uppercase()),
                    category: s(formats::by_id(fmt).map(|x| category_id(x.category)).unwrap_or("")),
                    size: s(format_bytes(f.size)),
                    folder: s(f.path.parent().map(tildify).unwrap_or_default()),
                }
            })
            .collect::<Vec<_>>(),
    )));
    if good.len() == 1 {
        let f = &good[0];
        let fmt = f.format.as_deref().and_then(formats::by_id);
        cs.set_files_title(s(middle_truncate(&f.name, 48)));
        cs.set_files_subtitle(s(format!(
            "{} · {} · {}",
            fmt.map(|x| x.description).unwrap_or("File"),
            format_bytes(f.size),
            f.path.parent().map(tildify).unwrap_or_default()
        )));
        cs.set_center_title(s(middle_truncate(&f.name, 15)));
        cs.set_center_detail(s(format!("{} · {}", fmt.map(|x| x.label).unwrap_or("File"), format_bytes(f.size))));
    } else {
        let total: u64 = good.iter().map(|f| f.size).sum();
        let kinds: Vec<String> = formats_in.iter().map(|f| f.to_uppercase()).collect();
        let kinds_short = format!("{}{}", kinds.iter().take(3).cloned().collect::<Vec<_>>().join(", "), if kinds.len() > 3 { "…" } else { "" });
        cs.set_files_title(s(plural(good.len(), "file", "files")));
        cs.set_files_subtitle(s(format!("{kinds_short} · {}", format_bytes(total))));
        cs.set_center_title(s(plural(good.len(), "file", "files")));
        cs.set_center_detail(s(kinds_short));
    }
    let mut warnings = vec![];
    if let Some(m) = good.iter().find(|f| f.mismatch) {
        warnings.push(format!(
            "“{}” is really a {} file.",
            middle_truncate(&m.name, 28),
            m.format.clone().unwrap_or_default().to_uppercase()
        ));
    }
    if !bad.is_empty() {
        warnings.push(format!(
            "Skipping {}: {}",
            if bad.len() == 1 { format!("“{}”", middle_truncate(&bad[0].name, 28)) } else { plural(bad.len(), "file", "files") },
            bad[0].error.clone().unwrap_or_else(|| "unsupported format".into())
        ));
    }
    cs.set_warning(s(warnings.join("\n")));

    let (available_count, any_target) = {
        let ses = app.session.borrow();
        (ses.targets.iter().filter(|t| t.available).count(), !ses.targets.is_empty())
    };
    cs.set_no_targets(s(if !any_target {
        if from.is_none() {
            "These files have no output format in common. Convert them separately.".to_string()
        } else {
            "Nutshell has no conversions for this format yet.".to_string()
        }
    } else if available_count == 0 {
        "Every conversion here needs a tool that isn't installed. See Settings → Dependencies.".to_string()
    } else {
        String::new()
    }));

    ensure_screen(app);
    load_file_icon(app, &good, from.as_deref());
    show_menu(app);
    present(app, token);

    // Slow probes (sheet names, page counts) off the UI thread.
    if good.len() == 1 {
        let path = good[0].path.clone();
        let fmt = good[0].format.clone().unwrap_or_default();
        load_details(app, serial, path, fmt);
    }
}

/// Ring order: the format last used for this source (if remembered), then
/// recently used formats, then the registry's popular list for the source,
/// then registry order. Only available targets.
fn ring_order<'a>(targets: &'a [TargetInfo], from: Option<&str>, files: usize, settings: &Settings) -> Vec<&'a TargetInfo> {
    let mut order: Vec<&TargetInfo> = vec![];
    let mut push = |id: &str| {
        if let Some(t) = targets.iter().find(|t| t.id == id && t.available) {
            if !order.iter().any(|o| o.id == t.id) {
                order.push(t);
            }
        }
    };
    // Several PDFs selected: merging them is the likely intent.
    if files > 1 {
        push(Op::Merge.id());
    }
    if settings.remember_last_format {
        if let Some(last) = from.and_then(|f| settings.last_format.get(f)) {
            push(last);
        }
    }
    for id in &settings.recent_formats {
        push(id);
    }
    for id in from.map(conversion::registry::popular_for).unwrap_or(&[]) {
        push(id);
    }
    for t in targets {
        push(t.id);
    }
    order
}

/// (Re)build the ring for the current files and switch to it.
fn show_menu(app: &Rc<App>) {
    let cs = app.popup.global::<ConvertState>();
    let settings = app.settings.borrow().clone();
    let (cards, petal): (Vec<Chip>, Option<SizePetal>) = {
        let mut ses = app.session.borrow_mut();
        let petal = size_petal(&ses.targets, &ses.files, ses.from.as_deref());
        let covered: &[&str] = petal.as_ref().map(|p| p.covers).unwrap_or(&[]);
        let order = ring_order(&ses.targets, ses.from.as_deref(), ses.files.len(), &settings);
        let take = if petal.is_some() { RING_CARDS - 1 } else { RING_CARDS };
        let cards: Vec<&'static str> = order.iter().map(|t| t.id).filter(|id| !covered.contains(id)).take(take).collect();
        let mut chips: Vec<Chip> = cards
            .iter()
            .filter_map(|id| ses.targets.iter().find(|t| t.id == *id))
            .map(|t| Chip { id: s(t.id), label: s(t.label), note: s(t.note.unwrap_or("")), expands: false })
            .collect();
        if let Some(p) = &petal {
            chips.push(Chip { id: s(SIZE_CARD), label: s(p.label), note: s(p.note), expands: true });
        }
        ses.cards = cards;
        ses.selected = None;
        (chips, petal)
    };
    match petal {
        Some(p) => {
            cs.set_size_title(s(p.title));
            cs.set_size_rows(ModelRc::new(VecModel::from(p.rows)));
        }
        None => cs.set_size_rows(ModelRc::default()),
    }
    cs.set_size_open(false);
    cs.set_size_active(0);
    let more = {
        let ses = app.session.borrow();
        ses.targets.iter().filter(|t| !ses.cards.contains(&t.id)).count()
    };
    let n = cards.len() as i32;
    cs.set_cards(ModelRc::new(VecModel::from(cards)));
    cs.set_more_count(more as i32);
    cs.set_focus_slot(if n > 0 || more > 0 { 0 } else { -1 });
    cs.set_hover_slot(-1);
    cs.set_search(s(""));
    cs.set_picker_open(false);
    rebuild_rows(app, "", false);
    refresh_selection(app);
    cs.set_phase(s("menu"));
    app.popup.invoke_focus_main();
}

/// The size petal: one segment of the ring for making files smaller, which
/// opens a short list of ready-made sizes.
struct SizePetal {
    label: &'static str,
    note: &'static str,
    title: &'static str,
    rows: Vec<Chip>,
    /// Targets the petal stands for, kept off the other cards.
    covers: &'static [&'static str],
}

fn size_row(id: String, label: impl Into<SharedString>, note: impl Into<SharedString>) -> Chip {
    Chip { id: s(id), label: label.into(), note: note.into(), expands: false }
}

fn size_petal(targets: &[TargetInfo], files: &[FileInfo], from: Option<&str>) -> Option<SizePetal> {
    let avail = |id: &str| targets.iter().any(|t| t.id == id && t.available);
    if from == Some("pdf") {
        if !avail("compress") {
            return None;
        }
        let rows = vec![
            size_row("compress|level=light".into(), "Light", "Pictures at 300 dpi, for printing"),
            size_row("compress|level=balanced".into(), "Balanced", "150 dpi, for reading on screen"),
            size_row("compress|level=strong".into(), "Strong", "96 dpi, the smallest file"),
            target_row(),
        ];
        return Some(SizePetal { label: "Compress", note: "", title: "MAKE THE PDF SMALLER", rows, covers: &["compress"] });
    }
    if from.is_some_and(formats::is_video) {
        if !avail("compress") {
            return None;
        }
        let rows = vec![
            size_row("compress|size=1080".into(), "1080p", "Full HD"),
            size_row("compress|size=720".into(), "720p", "HD, good for sharing"),
            size_row("compress|size=480".into(), "480p", "The smallest file"),
            size_row("compress|size=original".into(), "Same size", "Smaller file, same resolution"),
            target_row(),
        ];
        return Some(SizePetal { label: "Resize", note: "", title: "VIDEO SIZE", rows, covers: &["compress"] });
    }
    if !avail("resize") {
        return None;
    }
    // For one image, show what each size comes to and hide sizes it's already under.
    let dims = (files.len() == 1).then(|| engines::image::dimensions(&files[0].path)).flatten();
    let mut rows = vec![];
    for scale in ["75%", "50%", "25%", "1920", "1280"] {
        let label = if scale.ends_with('%') { scale.to_string() } else { format!("{scale} px") };
        match dims {
            Some((w, h)) => match engines::image::scaled_size(w, h, scale) {
                Ok(Some((nw, nh))) => rows.push(size_row(format!("resize|scale={scale}"), label, format!("{nw} × {nh}"))),
                _ => continue,
            },
            None if scale.ends_with('%') => rows.push(size_row(format!("resize|scale={scale}"), label, "of the width and height")),
            None => rows.push(size_row(format!("resize|scale={scale}"), label, "longest side, at most")),
        }
    }
    if avail("compress") {
        rows.push(size_row("compress|level=balanced".into(), "Smaller file", "Same size, lower quality"));
        rows.push(target_row());
    }
    Some(SizePetal { label: "Resize", note: "", title: "IMAGE SIZE", rows, covers: &["resize", "compress"] })
}

/// The size list's way into typing a file size.
fn target_row() -> Chip {
    size_row("compress|target".into(), "Target size…", "Type the largest file size")
}

/// A size from the size petal's list: set its option and go. "Target size…"
/// opens the options instead, to type the size.
fn choose_size(app: &Rc<App>, id: &str) {
    if app.session.borrow().job.is_some() {
        return;
    }
    let (target, setting) = id.split_once('|').unwrap_or((id, ""));
    if !app.session.borrow().targets.iter().any(|t| t.id == target && t.available) {
        return;
    }
    let cs = app.popup.global::<ConvertState>();
    cs.set_level(s("balanced"));
    cs.set_target_size(s(""));
    match setting.split_once('=') {
        Some(("scale", v)) => cs.set_scale(s(v)),
        Some(("level", v)) => cs.set_level(s(v)),
        Some(("size", v)) => cs.set_video_size(s(v)),
        _ => {}
    }
    cs.set_size_open(false);
    app.session.borrow_mut().selected = Some(target.to_string());
    refresh_selection(app);
    let overwrite = app.settings.borrow().collision == conversion::output::Collision::Overwrite;
    if setting == "target" || (overwrite && !cs.get_conflict().is_empty()) {
        // type the size, or show the panel so the replacement warning is seen
        cs.set_phase(s("ready"));
        app.popup.invoke_focus_main();
    } else {
        convert(app);
    }
}

/// "Compress PDF", "Resize 3 files"
fn what(ses: &Session) -> String {
    match (ses.files.len(), ses.from.as_deref()) {
        (1, Some(f)) => formats::by_id(f).map(|x| x.label).unwrap_or(f).to_string(),
        (n, _) => plural(n, "file", "files"),
    }
}

/// The file manager's icon for the file type, at its display size.
fn load_file_icon(app: &Rc<App>, files: &[FileInfo], from: Option<&str>) {
    let cs = app.popup.global::<ConvertState>();
    let mime = from.and_then(formats::by_id).map(|f| f.mime);
    let px = (ICON_SIZE * scale_for(app).max(1.0)).round() as u32;
    let image = mime.and_then(|m| file_icon::file_icon(&files[0].path, m, px)).and_then(|icon| match icon {
        FileIcon::Path(p) => slint::Image::load_from_path(&p).ok(),
        FileIcon::Rgba { width, height, pixels } => {
            let buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&pixels, width, height);
            Some(slint::Image::from_rgba8(buf))
        }
    });
    cs.set_has_file_icon(image.is_some());
    cs.set_file_icon(image.unwrap_or_default());
}

fn common_targets(formats_in: &[String]) -> Vec<TargetInfo> {
    let mut lists: Vec<Vec<TargetInfo>> = formats_in.iter().map(|f| conversion::targets(f)).collect();
    let Some(mut base) = (if lists.is_empty() { None } else { Some(lists.remove(0)) }) else {
        return vec![];
    };
    for other in &lists {
        base.retain_mut(|t| match other.iter().find(|o| o.id == t.id) {
            Some(o) => {
                t.available &= o.available;
                if t.missing_tool.is_none() {
                    t.missing_tool = o.missing_tool;
                }
                t.options.retain(|op| o.options.contains(op));
                t.lossy |= o.lossy;
                t.multi_output |= o.multi_output;
                t.can_combine &= o.can_combine;
                if t.note != o.note {
                    t.note = None;
                }
                true
            }
            None => false,
        });
    }
    base
}

fn load_details(app: &Rc<App>, serial: u64, path: PathBuf, fmt: String) {
    let wants_sheets = matches!(fmt.as_str(), "xlsx" | "xls" | "ods");
    let wants_pages = fmt == "pdf";
    if !wants_sheets && !wants_pages {
        return;
    }
    app.rt.spawn(async move {
        let sheets = if wants_sheets { engines::sheet::list_sheets(&path).unwrap_or_default() } else { vec![] };
        let pages = if wants_pages && nutshell_core::conversion::tools::available(conversion::registry::Tool::Poppler) {
            let work = conversion::scratch_root();
            let _ = std::fs::create_dir_all(&work);
            let ctx = Ctx { cancel: CancellationToken::new(), progress: Arc::new(|_| {}), work };
            engines::poppler::info(&ctx, &path).await.ok().map(|i| i.pages)
        } else {
            None
        };
        on_ui(move |app| {
            if app.session.borrow().serial != serial {
                return;
            }
            {
                let mut ses = app.session.borrow_mut();
                ses.sheets = sheets;
                ses.page_count = pages;
            }
            refresh_selection(app);
        });
    });
}

// ---------------------------------------------------------------------------
// format list

fn match_score(query: &str, fields: &[&str]) -> u32 {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return 1;
    }
    let mut best = 0;
    for f in fields {
        let f = f.to_lowercase();
        let score = if f == q {
            100
        } else if f.starts_with(&q) {
            80
        } else if f.split(|c: char| c.is_whitespace() || "-–—/(".contains(c)).any(|w| w.starts_with(&q)) {
            60
        } else if f.contains(&q) {
            40
        } else {
            let mut qi = q.chars().peekable();
            for c in f.chars() {
                if qi.peek() == Some(&c) {
                    qi.next();
                }
            }
            if qi.peek().is_none() {
                10
            } else {
                0
            }
        };
        best = best.max(score);
    }
    best
}

fn header(label: &str) -> FormatRow {
    FormatRow { header: true, label: s(label.to_uppercase()), ..Default::default() }
}

fn item(t: &TargetInfo, recent: bool) -> FormatRow {
    FormatRow {
        header: false,
        id: s(t.id),
        label: s(t.label),
        description: s(t.description),
        category: s(category_id(t.category)),
        available: t.available,
        reason: s(t.missing_tool.map(|m| format!("Needs {m}")).unwrap_or_default()),
        recent,
        multi: t.multi_output,
    }
}

/// Rows of the "More formats" dropdown: every target not already on a card,
/// grouped by category; when searching, every matching target.
fn rebuild_rows(app: &Rc<App>, query: &str, from_search: bool) {
    let mut ses = app.session.borrow_mut();
    let mut rows: Vec<FormatRow> = vec![];
    if !query.trim().is_empty() {
        let mut scored: Vec<(u32, &TargetInfo)> = ses
            .targets
            .iter()
            .map(|t| {
                let cat = t.category.label();
                (match_score(query, &[t.label, t.id, t.description, cat]), t)
            })
            .filter(|(sc, _)| *sc > 0)
            .collect();
        scored.sort_by(|a, b| b.1.available.cmp(&a.1.available).then(b.0.cmp(&a.0)).then(a.1.label.cmp(b.1.label)));
        rows.extend(scored.into_iter().map(|(_, t)| item(t, false)));
    } else {
        let mut tools: Vec<&TargetInfo> = ses.targets.iter().filter(|t| t.op.is_some() && !ses.cards.contains(&t.id)).collect();
        if !tools.is_empty() {
            tools.sort_by_key(|t| !t.available);
            rows.push(header("Tools"));
            rows.extend(tools.into_iter().map(|t| item(t, false)));
        }
        for cat in CATEGORY_ORDER {
            let mut in_cat: Vec<&TargetInfo> =
                ses.targets.iter().filter(|t| t.op.is_none() && t.category == cat && !ses.cards.contains(&t.id)).collect();
            if in_cat.is_empty() {
                continue;
            }
            in_cat.sort_by_key(|t| !t.available);
            rows.push(header(cat.label()));
            rows.extend(in_cat.into_iter().map(|t| item(t, false)));
        }
    }
    ses.row_ids = rows.iter().map(|r| (!r.header).then(|| r.id.to_string())).collect();
    ses.row_available = rows.iter().map(|r| !r.header && r.available).collect();
    drop(ses);

    let cs = app.popup.global::<ConvertState>();
    cs.set_rows(ModelRc::new(VecModel::from(rows)));
    let _ = from_search;
    cs.set_active_index(next_index(&app.session.borrow(), -1, 1));
}

/// Next selectable row from `cur` moving `dir` rows (±1 wraps, larger jumps clamp).
fn next_index(ses: &Session, cur: i32, dir: i32) -> i32 {
    let sel: Vec<i32> = ses.row_available.iter().enumerate().filter(|(_, a)| **a).map(|(i, _)| i as i32).collect();
    if sel.is_empty() {
        return -1;
    }
    let Some(pos) = sel.iter().position(|&i| i == cur) else {
        return if dir >= 0 {
            *sel.iter().find(|&&i| i > cur).unwrap_or(&sel[0])
        } else {
            *sel.iter().rev().find(|&&i| i < cur).unwrap_or(sel.last().unwrap())
        };
    };
    let n = sel.len() as i32;
    let next = if dir.abs() == 1 { (pos as i32 + dir).rem_euclid(n) } else { (pos as i32 + dir).clamp(0, n - 1) };
    sel[next as usize]
}

/// A format was picked from the ring or the dropdown: convert right away,
/// unless the route has options to set or would replace existing files.
fn choose(app: &Rc<App>, id: &str) {
    let ok = app.session.borrow().targets.iter().any(|t| t.id == id && t.available);
    if !ok || app.session.borrow().job.is_some() {
        return;
    }
    app.session.borrow_mut().selected = Some(id.to_string());
    let cs = app.popup.global::<ConvertState>();
    cs.set_picker_open(false);
    if !cs.get_search().is_empty() {
        cs.set_search(s(""));
        rebuild_rows(app, "", false);
    }
    refresh_selection(app);
    if needs_options(app) {
        cs.set_phase(s("ready"));
        app.popup.invoke_focus_main();
    } else {
        convert(app);
    }
}

/// The options panel is shown when the chosen route has settings, or when
/// converting would overwrite existing files (so the warning is seen).
fn needs_options(app: &Rc<App>) -> bool {
    let cs = app.popup.global::<ConvertState>();
    let overwrite = app.settings.borrow().collision == conversion::output::Collision::Overwrite;
    cs.get_show_sheet()
        || cs.get_show_pages()
        || cs.get_show_dpi()
        || cs.get_show_quality()
        || cs.get_show_layout()
        || cs.get_show_combine()
        || cs.get_show_level()
        || cs.get_show_scale()
        || cs.get_show_video_size()
        || cs.get_show_angle()
        || (overwrite && !cs.get_conflict().is_empty())
}

/// Push everything that depends on the selected target into the UI.
fn refresh_selection(app: &Rc<App>) {
    let cs = app.popup.global::<ConvertState>();
    let settings = app.settings.borrow().clone();
    let ses = app.session.borrow();
    let target = ses.selected.as_ref().and_then(|id| ses.targets.iter().find(|t| t.id == id)).cloned();
    cs.set_selected_id(s(target.as_ref().map(|t| t.id).unwrap_or("")));
    cs.set_selected_label(s(target.as_ref().map(|t| t.label).unwrap_or("")));
    cs.set_selected_title(s(match &target {
        Some(t) if t.op.is_some() => format!("{} {}", t.label, what(&ses)),
        Some(t) => format!("Convert to {}", t.label),
        None => String::new(),
    }));
    let has = |o: RouteOption| target.as_ref().is_some_and(|t| t.options.contains(&o));
    let single = ses.files.len() == 1;

    let show_sheet = has(RouteOption::Sheet) && single && !ses.sheets.is_empty();
    cs.set_show_sheet(show_sheet);
    if show_sheet {
        cs.set_sheets(ModelRc::new(VecModel::from(ses.sheets.iter().map(|x| s(x.as_str())).collect::<Vec<_>>())));
        if !ses.sheets.iter().any(|x| x.as_str() == cs.get_sheet().as_str()) {
            cs.set_sheet(s(ses.sheets[0].as_str()));
        }
    }
    cs.set_show_pages(has(RouteOption::PageRange));
    let extract = target.as_ref().is_some_and(|t| t.op == Some(Op::Extract));
    cs.set_page_placeholder(s(match ses.page_count {
        _ if extract => "e.g. 2-5".to_string(),
        Some(1) => "1 page".to_string(),
        Some(n) if single => format!("All {n} pages"),
        _ => "All pages".to_string(),
    }));
    cs.set_show_level(has(RouteOption::Level));
    cs.set_show_scale(has(RouteOption::Scale));
    cs.set_show_video_size(has(RouteOption::VideoSize));
    cs.set_show_target(has(RouteOption::TargetSize));
    cs.set_show_angle(has(RouteOption::Angle));
    cs.set_show_dpi(has(RouteOption::Resolution));
    cs.set_show_quality(has(RouteOption::Quality));
    cs.set_lossless_at_max(target.as_ref().is_some_and(|t| t.id == "webp"));
    cs.set_show_layout(has(RouteOption::PageLayout));
    cs.set_show_combine(has(RouteOption::PageLayout) && ses.files.len() > 1 && target.as_ref().is_some_and(|t| t.can_combine));

    let mut note = target.as_ref().and_then(|t| t.note).unwrap_or("").to_string();
    if target.as_ref().is_some_and(|t| t.lossy) && note.is_empty() {
        note = "Some formatting or quality may be lost in this conversion.".into();
    }
    cs.set_note(s(note));

    // defaults from settings for a fresh choice
    if cs.get_dpi().is_empty() {
        cs.set_dpi(s(settings.raster_dpi.to_string()));
    }
    drop(ses);
    update_footer(app);
}

/// Reset per-conversion options to the user's defaults (each popup open).
fn reset_options(app: &Rc<App>) {
    let cs = app.popup.global::<ConvertState>();
    let st = app.settings.borrow();
    cs.set_quality(st.image_quality as f32);
    cs.set_dpi(s(st.raster_dpi.to_string()));
    cs.set_page_size(s(st.pdf_page_size.as_str()));
    cs.set_orientation(s("auto"));
    cs.set_fit(s("fit"));
    cs.set_combine(s("one"));
    cs.set_page_range(s(""));
    cs.set_sheet(s(""));
    cs.set_level(s("balanced"));
    cs.set_scale(s("50%"));
    cs.set_video_size(s("720"));
    cs.set_target_size(s(""));
    cs.set_target_unit(s("MB"));
    cs.set_angle(s("90"));
}

fn page_range_valid(spec: &str) -> bool {
    let spec = spec.trim();
    if spec.is_empty() {
        return true;
    }
    spec.split(',').all(|part| {
        let part = part.trim();
        let mut it = part.splitn(2, '-');
        let a = it.next().unwrap_or("").trim();
        let b = it.next().map(str::trim);
        let num = |x: &str| x.is_empty() || x.parse::<u32>().is_ok_and(|n| n > 0);
        match b {
            None => !a.is_empty() && num(a),
            Some(b) => num(a) && num(b) && !(a.is_empty() && b.is_empty()),
        }
    })
}

/// The "Max size" field in bytes: `Ok(None)` when empty, `Err` when it isn't
/// a positive number. Units are decimal (1 MB = 1,000,000 bytes).
fn parse_target(text: &str, unit: &str) -> Result<Option<u64>, ()> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let n: f64 = text.replace(',', ".").parse().map_err(|_| ())?;
    let bytes = n * if unit == "KB" { 1e3 } else { 1e6 };
    if bytes.is_finite() && bytes >= 1.0 {
        Ok(Some(bytes as u64))
    } else {
        Err(())
    }
}

fn build_request(app: &Rc<App>) -> Option<Request> {
    let cs = app.popup.global::<ConvertState>();
    let ses = app.session.borrow();
    let to = ses.selected.clone()?;
    let target = ses.targets.iter().find(|t| t.id == to)?;
    let settings = app.settings.borrow();
    let has = |o: RouteOption| target.options.contains(&o);
    let options = ConvertOptions {
        quality: has(RouteOption::Quality).then(|| cs.get_quality().round().clamp(1.0, 100.0) as u8),
        dpi: has(RouteOption::Resolution).then(|| cs.get_dpi().parse().unwrap_or(settings.raster_dpi)),
        page_range: Some(cs.get_page_range().trim().to_string()).filter(|r| has(RouteOption::PageRange) && !r.is_empty()),
        page_size: has(RouteOption::PageLayout).then(|| cs.get_page_size().to_string()),
        orientation: has(RouteOption::PageLayout).then(|| cs.get_orientation().to_string()),
        image_fit: has(RouteOption::PageLayout).then(|| cs.get_fit().to_string()),
        sheet: Some(cs.get_sheet().to_string()).filter(|x| has(RouteOption::Sheet) && !x.is_empty()),
        level: has(RouteOption::Level).then(|| cs.get_level().to_string()),
        scale: has(RouteOption::Scale).then(|| cs.get_scale().to_string()),
        video_size: has(RouteOption::VideoSize).then(|| cs.get_video_size().to_string()),
        target_size: parse_target(&cs.get_target_size(), &cs.get_target_unit()).ok().flatten().filter(|_| has(RouteOption::TargetSize)),
        angle: has(RouteOption::Angle).then(|| cs.get_angle().parse().unwrap_or(90)),
    };
    Some(Request {
        inputs: ses.files.iter().map(|f| f.path.clone()).collect(),
        to,
        options,
        output_dir: settings.output_dir.clone(),
        collision: settings.collision,
        combine: target.can_combine && ses.files.len() > 1 && cs.get_combine() == "one",
    })
}

fn update_footer(app: &Rc<App>) {
    let cs = app.popup.global::<ConvertState>();
    let range_ok = !cs.get_show_pages() || page_range_valid(&cs.get_page_range());
    cs.set_page_range_invalid(!range_ok);
    let target_ok = !cs.get_show_target() || parse_target(&cs.get_target_size(), &cs.get_target_unit()).is_ok();
    cs.set_target_invalid(!target_ok);
    let req = build_request(app);
    let ses = app.session.borrow();
    let settings = app.settings.borrow();

    let op = req.as_ref().and_then(|r| Op::from_id(&r.to));
    let label = match (&req, op, ses.files.len()) {
        (Some(_), Some(Op::Merge), n) => format!("Merge {n} PDFs"),
        (Some(_), Some(Op::Extract), 1) => "Extract pages".into(),
        (Some(_), Some(op), 1) => op.label().into(),
        (Some(_), Some(op), n) => format!("{} {n} files", op.label()),
        (Some(r), None, 1) => format!("Convert to {}", registry::target_label(&r.to)),
        (Some(r), None, n) if r.combine => format!("Combine {n} into PDF"),
        (Some(_), None, n) => format!("Convert {n} files"),
        (None, ..) => "Convert".into(),
    };
    cs.set_convert_label(s(label));
    // Extracting needs to know which pages.
    let range_given = op != Some(Op::Extract) || !cs.get_page_range().trim().is_empty();
    cs.set_can_convert(req.is_some() && range_ok && target_ok && range_given && !ses.files.is_empty());

    let multi = ses.selected.as_ref().and_then(|id| ses.targets.iter().find(|t| t.id == id)).is_some_and(|t| t.multi_output);
    cs.set_output_hint(s(match &settings.output_dir {
        Some(d) => format!("Saves to {}", tildify(d)),
        None if multi => "Pages are saved in a new folder next to the original".into(),
        None if ses.files.len() > 1 => "Saves next to the originals".into(),
        None => format!("Saves to {}", ses.files.first().and_then(|f| f.path.parent()).map(tildify).unwrap_or_default()),
    }));

    let conflict = req
        .as_ref()
        .map(conversion::conflicts)
        .and_then(|c| c.first().cloned().map(|first| (first, c.len())))
        .map(|(first, n)| {
            let name = middle_truncate(&file_name(&first), 34);
            match (settings.collision, n) {
                (conversion::output::Collision::Overwrite, 1) => format!("Will replace the existing “{name}”"),
                (conversion::output::Collision::Overwrite, n) => format!("Will replace {n} existing files"),
                (_, 1) => format!("“{name}” exists — the new file gets a number"),
                (_, n) => format!("{n} outputs exist — new files get a number"),
            }
        })
        .unwrap_or_default();
    cs.set_conflict(s(conflict));
}

// ---------------------------------------------------------------------------
// converting

fn convert(app: &Rc<App>) {
    let cs = app.popup.global::<ConvertState>();
    if !cs.get_can_convert() {
        return;
    }
    if let Some(req) = build_request(app) {
        run(app, req);
    }
}

fn run(app: &Rc<App>, req: Request) {
    let cs = app.popup.global::<ConvertState>();
    let to_label = registry::target_label(&req.to).to_string();
    let subject = if req.inputs.len() == 1 {
        middle_truncate(&file_name(&req.inputs[0]), 40)
    } else {
        plural(req.inputs.len(), "file", "files")
    };
    cs.set_running_title(s(match Op::from_id(&req.to) {
        Some(Op::Merge) => format!("Merging {}", plural(req.inputs.len(), "PDF", "PDFs")),
        Some(op) => format!("{} {subject}", op.verb_ing()),
        None => format!("Converting {subject} to {to_label}"),
    }));
    cs.set_stage(s("Starting…"));
    cs.set_progress(0.0);
    cs.set_progress_known(false);
    cs.set_phase(s("running"));
    app.popup.invoke_focus_main();

    let cancel = CancellationToken::new();
    let serial = {
        let mut ses = app.session.borrow_mut();
        ses.job = Some(cancel.clone());
        ses.last_request = Some(req.clone());
        ses.serial
    };
    let history = app.history.clone();
    let (history_on, limit) = {
        let st = app.settings.borrow();
        (st.history_enabled, st.history_limit)
    };

    // Progress: coalesce to ~15 updates/s; never move backwards.
    let last = Arc::new(Mutex::new((Instant::now() - Duration::from_secs(1), 0f32)));
    let progress: conversion::ProgressFn = Arc::new(move |p: Progress| {
        let mut l = last.lock().unwrap();
        let frac = p.fraction.map(|f| f.max(l.1));
        if l.0.elapsed() < Duration::from_millis(66) && frac.is_some_and(|f| f < 1.0) {
            return;
        }
        *l = (Instant::now(), frac.unwrap_or(l.1));
        let stage = p.stage;
        on_ui(move |app| {
            let cs = app.popup.global::<ConvertState>();
            if cs.get_phase() != "running" {
                return;
            }
            if let Some(f) = frac {
                cs.set_progress(f);
                cs.set_progress_known(true);
            }
            if !stage.is_empty() {
                cs.set_stage(s(stage));
            }
        });
    });

    let started = Instant::now();
    app.rt.spawn(async move {
        let to = req.to.clone();
        let results = conversion::execute(req.clone(), cancel, progress).await;
        log::info!("conversion to {to} finished in {:?}", started.elapsed());
        if history_on {
            record_history(&history, &results, &to, limit);
        }
        on_ui(move |app| finish(app, serial, req, results));
    });
}

fn record_history(history: &Arc<Mutex<Option<nutshell_core::history::History>>>, results: &[ItemResult], to: &str, limit: u32) {
    let guard = history.lock().unwrap();
    let Some(h) = guard.as_ref() else { return };
    for r in results {
        let status = match &r.error {
            None => Status::Success,
            Some(e) if e.code == "cancelled" => Status::Cancelled,
            Some(_) => Status::Failed,
        };
        let res = h.add(NewEntry {
            input_path: &r.input,
            from_format: r.from.as_deref().unwrap_or(""),
            to_format: to,
            outputs: &r.outputs,
            folder: r.folder.as_deref(),
            status,
            error: r.error.as_ref().map(|e| e.message.as_str()),
        });
        if let Err(e) = res {
            log::warn!("history: {e}");
        }
    }
    let _ = h.prune(limit);
}

fn finish(app: &Rc<App>, serial: u64, req: Request, results: Vec<ItemResult>) {
    app.session.borrow_mut().job = None;
    let ok: Vec<&ItemResult> = results.iter().filter(|r| r.error.is_none()).collect();
    let cancelled = results.iter().any(|r| r.error.as_ref().is_some_and(|e| e.code == "cancelled"));
    let failed: Vec<&ItemResult> = results.iter().filter(|r| r.error.as_ref().is_some_and(|e| e.code != "cancelled")).collect();

    // remember the choice
    if !ok.is_empty() {
        let mut st = app.settings.borrow_mut();
        for from in ok.iter().filter_map(|r| r.from.as_deref()).collect::<HashSet<_>>() {
            st.record_format(from, &req.to);
        }
        let snapshot = st.clone();
        drop(st);
        crate::app::save_settings(app, &snapshot);
        crate::settings_ui::refresh_history(app);
    }

    let visible = app.popup.window().is_visible();
    let to_label = registry::target_label(&req.to).to_string();
    let op = Op::from_id(&req.to);
    let cs = app.popup.global::<ConvertState>();

    if app.session.borrow().serial != serial {
        return;
    }
    app.session.borrow_mut().results = results.clone();

    if cancelled && ok.is_empty() && failed.is_empty() {
        // Back to where the conversion was started from.
        if needs_options(app) {
            cs.set_phase(s("ready"));
            app.popup.invoke_focus_main();
        } else {
            show_menu(app);
        }
        if !visible {
            crate::app::maybe_quit(app);
        }
        return;
    }

    if ok.is_empty() {
        let f = failed[0];
        let err = f.error.as_ref().unwrap();
        let verb = op.map(|o| o.label().to_lowercase()).unwrap_or_else(|| "convert".into());
        cs.set_error_title(s(if err.code == "not_smaller" {
            "Nothing to make smaller".to_string()
        } else if results.len() == 1 {
            format!("Couldn't {verb} “{}”", middle_truncate(&file_name(&f.input), 40))
        } else {
            format!("Couldn't {verb} {}", plural(results.len(), "file", "files"))
        }));
        cs.set_error_message(s(err.message.clone()));
        cs.set_error_action(s(if err.code == "missing_tool" { "Open Dependencies" } else { "" }));
        cs.set_phase(s("error"));
        if !visible {
            notify(app, "Conversion failed", &err.message, None, true);
            crate::app::maybe_quit(app);
        }
        return;
    }

    let outputs: Vec<&PathBuf> = ok.iter().flat_map(|r| r.outputs.iter()).collect();
    // What compressing saved, over the files that worked.
    let saved = (op == Some(Op::Compress)).then(|| {
        let size = |p: &Path| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
        let before: u64 = ok.iter().map(|r| size(&r.input)).sum();
        let after: u64 = ok.iter().flat_map(|r| r.outputs.iter()).map(|p| size(p)).sum();
        (before, after)
    });
    let percent = saved.filter(|(b, _)| *b > 0).map(|(b, a)| 100 - (a * 100 / b).min(100)).unwrap_or(0);
    let done = |n: usize| -> String {
        match op {
            Some(Op::Compress) if n == 1 => format!("Compressed, {percent}% smaller"),
            Some(Op::Compress) => format!("Compressed {}, {percent}% smaller", plural(n, "file", "files")),
            Some(Op::Merge) => format!("Merged {}", plural(n, "PDF", "PDFs")),
            Some(Op::Extract) => "Extracted the pages".into(),
            Some(o) if n == 1 => o.past().into(),
            Some(o) => format!("{} {}", o.past(), plural(n, "file", "files")),
            None if n == 1 => format!("Converted to {to_label}"),
            None => format!("Converted {} to {to_label}", plural(n, "file", "files")),
        }
    };
    let (title, subtitle) = if req.to == Op::Merge.id() && failed.is_empty() {
        let out = outputs.first().map(|p| file_name(p)).unwrap_or_default();
        (done(req.inputs.len()), out)
    } else if results.len() == 1 {
        let r = ok[0];
        match (&r.folder, r.outputs.len()) {
            (Some(folder), n) => (
                if op == Some(Op::Split) { format!("Split into {}", plural(n, "page", "pages")) } else { done(1) },
                format!("{} in “{}”", plural(n, "file", "files"), file_name(folder)),
            ),
            (None, _) => {
                let out = &r.outputs[0];
                let size = std::fs::metadata(out).map(|m| format_bytes(m.len())).unwrap_or_default();
                let size = match saved {
                    Some((before, _)) => format!("{size} (was {})", format_bytes(before)),
                    None => size,
                };
                (
                    done(1),
                    format!("{} · {} · {}", middle_truncate(&file_name(out), 44), size, out.parent().map(tildify).unwrap_or_default()),
                )
            }
        }
    } else if req.combine && failed.is_empty() {
        let out = outputs.first().map(|p| file_name(p)).unwrap_or_default();
        (format!("Combined {} into one PDF", plural(results.len(), "image", "images")), out)
    } else if failed.is_empty() {
        let place = outputs.first().and_then(|p| p.parent()).map(|d| format!("Saved in {}", tildify(d))).unwrap_or_default();
        let place = match saved {
            Some((b, a)) if b > a => format!("{} saved · {place}", format_bytes(b - a)),
            _ => place,
        };
        (done(results.len()), place)
    } else {
        let verb = match op {
            Some(Op::Extract) => "Extracted pages from",
            Some(o) => o.past(),
            None => "Converted",
        };
        (
            format!("{verb} {} of {}", ok.len(), plural(results.len(), "file", "files")),
            match op {
                Some(_) => format!("{} didn't work", plural(failed.len(), "file", "files")),
                None => format!("{} couldn't be converted", plural(failed.len(), "file", "files")),
            },
        )
    };
    cs.set_all_ok(failed.is_empty());
    cs.set_result_title(s(title.clone()));
    cs.set_result_subtitle(s(subtitle.clone()));
    cs.set_can_open(!outputs.is_empty());
    let rows: Vec<ResultItem> = results
        .iter()
        .flat_map(|r| -> Vec<ResultItem> {
            match &r.error {
                Some(e) => vec![ResultItem { name: s(file_name(&r.input)), path: s(""), ok: false, detail: s(e.message.clone()) }],
                None => match &r.folder {
                    Some(folder) => vec![ResultItem {
                        name: s(format!("{} — {}", file_name(folder), plural(r.outputs.len(), "file", "files"))),
                        path: s(folder.display().to_string()),
                        ok: true,
                        detail: s(""),
                    }],
                    None => r
                        .outputs
                        .iter()
                        .map(|o| ResultItem { name: s(file_name(o)), path: s(o.display().to_string()), ok: true, detail: s("") })
                        .collect(),
                },
            }
        })
        .collect();
    cs.set_results(ModelRc::new(VecModel::from(rows)));
    cs.set_phase(s("done"));
    app.popup.invoke_focus_main();

    if !visible {
        let target = ok[0].folder.clone().or_else(|| ok[0].outputs.first().cloned());
        notify(app, &title, &subtitle, target.as_deref(), !failed.is_empty());
        crate::app::maybe_quit(app);
    }
}

fn notify(app: &Rc<App>, title: &str, body: &str, target: Option<&Path>, is_error: bool) {
    if app.settings.borrow().notifications {
        nutshell_platform::desktop::notify(title, body, target, is_error);
    }
}

fn open_output(app: &Rc<App>, reveal: bool) {
    let target = {
        let ses = app.session.borrow();
        let r = ses.results.iter().find(|r| r.error.is_none());
        r.and_then(|r| r.folder.clone().or_else(|| r.outputs.first().cloned()))
    };
    let Some(t) = target else { return };
    if reveal {
        nutshell_platform::desktop::reveal(&t);
    } else {
        nutshell_platform::desktop::open(&t);
    }
    hide(app);
}

fn choose_files(app: &Rc<App>) {
    hide(app);
    let start = app
        .session
        .borrow()
        .suggestion
        .as_ref()
        .and_then(|s| s.folder.clone())
        .or_else(dirs::home_dir);
    std::thread::spawn(move || {
        let mut dlg = rfd::FileDialog::new().set_title("Choose files to convert");
        if let Some(dir) = start {
            dlg = dlg.set_directory(dir);
        }
        if let Some(files) = dlg.pick_files() {
            on_ui(move |app| open_files(app, files, ""));
        } else {
            on_ui(crate::app::maybe_quit);
        }
    });
}

// ---------------------------------------------------------------------------
// showing / hiding

pub fn present(app: &Rc<App>, token: &str) {
    let popup = &app.popup;
    let first_show = !popup.window().is_visible();
    if first_show {
        popup.set_active(true);
        reset_options_if_idle(app);
        popup.set_appear(false);
        ensure_screen(app);
        apply_anchor(app);
        place_window(app);
    }
    crate::app::show_window(popup.window(), token, false);
    trace_first_frame(popup.window());
    if first_show {
        // The real scale factor is known once the window exists.
        apply_anchor(app);
        place_window(app);
    }
    popup.invoke_focus_main();
    let weak = popup.as_weak();
    slint::Timer::single_shot(Duration::from_millis(16), move || {
        if let Some(p) = weak.upgrade() {
            p.set_appear(true);
        }
    });
}

/// Ask once per opening where the pointer is and what the monitor looks
/// like (None on Wayland, where the compositor places the window).
fn ensure_screen(app: &Rc<App>) {
    if app.popup.window().is_visible() || app.session.borrow().screen_known {
        return;
    }
    let screen = placement::screen();
    let mut ses = app.session.borrow_mut();
    ses.screen = screen;
    ses.screen_known = true;
    if screen.is_none() {
        ses.anchor = None;
    }
}

fn scale_for(app: &Rc<App>) -> f32 {
    let w = app.popup.window();
    if w.is_visible() {
        w.scale_factor()
    } else {
        app.session.borrow().screen.and_then(|sc| sc.scale).unwrap_or_else(|| w.scale_factor())
    }
    .max(0.5)
}

/// Leave the middle of the ring open over the file manager's own icon.
fn apply_anchor(app: &Rc<App>) {
    let cs = app.popup.global::<ConvertState>();
    let anchor = app.session.borrow().anchor;
    let scale = scale_for(app);
    cs.set_anchored(anchor.is_some());
    if let Some(r) = anchor {
        cs.set_anchor_width(r.w as f32 / scale);
        cs.set_anchor_height(r.h as f32 / scale);
    }
}

/// Put the window so the file (icon, or else the pointer) sits at the ring's
/// centre, inside the usable area of that monitor. Where the platform owns
/// window placement (Wayland) there is no screen info and nothing to do.
fn place_window(app: &Rc<App>) {
    let (screen, anchor) = {
        let ses = app.session.borrow();
        (ses.screen, ses.anchor)
    };
    let Some(screen) = screen else { return };
    let popup = &app.popup;
    let scale = scale_for(app);
    let target = anchor.map(|r| r.center()).unwrap_or(screen.pointer);
    let px = |v: f32| (v * scale).round() as i32;
    let pos = placement::place(
        target,
        (px(popup.get_focus_x()), px(popup.get_focus_y())),
        (px(popup.get_window_width()), px(popup.get_window_height())),
        &screen.work,
    );
    log::debug!("popup at {pos:?}: target {target:?}, scale {scale}, work {:?}, anchored {}", screen.work, anchor.is_some());
    popup.window().set_position(slint::PhysicalPosition::new(pos.0, pos.1));
}

fn reset_options_if_idle(app: &Rc<App>) {
    if app.session.borrow().job.is_none() {
        reset_options(app);
        // the selected target's option rows need the defaults applied
        let cs = app.popup.global::<ConvertState>();
        if cs.get_phase() == "ready" {
            refresh_selection(app);
        }
    }
}

pub fn hide(app: &Rc<App>) {
    let popup = &app.popup;
    if !popup.window().is_visible() {
        return;
    }
    popup.global::<ConvertState>().set_picker_open(false);
    popup.set_appear(false);
    let weak = popup.as_weak();
    // let the fade-out play before unmapping
    slint::Timer::single_shot(Duration::from_millis(110), move || {
        if let Some(p) = weak.upgrade() {
            if !p.get_appear() {
                let _ = p.hide();
                crate::app::with_app(|app| {
                    app.session.borrow_mut().screen_known = false;
                    release(app);
                    crate::app::maybe_quit(app);
                });
            }
        }
    });
}

/// Drop what only the visible popup needs (icon, lists, results). The
/// window itself is destroyed by hide(); everything is rebuilt on open.
fn release(app: &Rc<App>) {
    if app.session.borrow().job.is_some() || app.popup.window().is_visible() {
        return;
    }
    app.popup.set_active(false);
    let cs = app.popup.global::<ConvertState>();
    cs.set_file_icon(slint::Image::default());
    cs.set_has_file_icon(false);
    cs.set_files(ModelRc::default());
    cs.set_cards(ModelRc::default());
    cs.set_rows(ModelRc::default());
    cs.set_results(ModelRc::default());
    cs.set_sheets(ModelRc::default());
    cs.set_size_rows(ModelRc::default());
    cs.set_size_open(false);
    let mut ses = app.session.borrow_mut();
    ses.serial += 1; // late async results for this session are dropped
    ses.files.clear();
    ses.targets.clear();
    ses.cards.clear();
    ses.row_ids.clear();
    ses.row_available.clear();
    ses.sheets.clear();
    ses.results.clear();
    ses.suggestion = None;
    ses.screen = None;
    ses.screen_known = false;
    ses.anchor = None;
}

/// Measurement aid: with NUTSHELL_TRACE set, print the wall-clock time of the
/// first frame rendered after each show (compare with when the shortcut ran).
pub fn trace_first_frame(w: &slint::Window) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static INSTALLED: AtomicBool = AtomicBool::new(false);
    static PENDING: AtomicBool = AtomicBool::new(false);
    if std::env::var_os("NUTSHELL_TRACE").is_none() {
        return;
    }
    PENDING.store(true, Ordering::SeqCst);
    if !INSTALLED.swap(true, Ordering::SeqCst) {
        let _ = w.set_rendering_notifier(|state, _| {
            if matches!(state, slint::RenderingState::AfterRendering) && PENDING.swap(false, Ordering::SeqCst) {
                let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
                eprintln!("NUTSHELL_FRAME {:.6}", t.as_secs_f64());
            }
        });
    }
}

pub fn job_running(app: &Rc<App>) -> bool {
    app.session.borrow().job.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_sizes() {
        assert_eq!(parse_target("", "MB"), Ok(None));
        assert_eq!(parse_target(" 2 ", "MB"), Ok(Some(2_000_000)));
        assert_eq!(parse_target("1,5", "MB"), Ok(Some(1_500_000)));
        assert_eq!(parse_target("200", "KB"), Ok(Some(200_000)));
        for bad in ["0", "-1", "x", "2 MB", "inf", "nan"] {
            assert_eq!(parse_target(bad, "MB"), Err(()), "{bad:?}");
        }
    }

    #[test]
    fn page_ranges() {
        for ok in ["", "1", "1-3", "1-3, 5", "2-", "-4", " 1 , 2 "] {
            assert!(page_range_valid(ok), "{ok:?}");
        }
        for bad in ["0", "a", "1--2", "-", "1,,2", "3-x"] {
            assert!(!page_range_valid(bad), "{bad:?}");
        }
    }

    #[test]
    fn scoring_prefers_prefix_and_exact() {
        assert_eq!(match_score("png", &["PNG", "png", "Portable Network Graphics"]), 100);
        assert!(match_score("port", &["PNG", "png", "Portable Network Graphics"]) >= 80);
        assert!(match_score("netw", &["PNG", "png", "Portable Network Graphics"]) >= 60);
        assert_eq!(match_score("zzz", &["PNG"]), 0);
        assert_eq!(match_score("pg", &["PNG"]), 10);
    }

    fn session(avail: &[bool]) -> Session {
        Session { row_available: avail.to_vec(), ..Default::default() }
    }

    #[test]
    fn keyboard_navigation_skips_headers_and_unavailable() {
        // header, item, item(unavailable), header, item
        let s = session(&[false, true, false, false, true]);
        assert_eq!(next_index(&s, -1, 1), 1);
        assert_eq!(next_index(&s, 1, 1), 4);
        assert_eq!(next_index(&s, 4, 1), 1); // wraps
        assert_eq!(next_index(&s, 1, -1), 4); // wraps backwards
        assert_eq!(next_index(&s, 1, 8), 4); // page jump clamps
        assert_eq!(next_index(&session(&[false, false]), -1, 1), -1);
    }

    fn ids(v: Vec<&TargetInfo>) -> Vec<&'static str> {
        v.into_iter().map(|t| t.id).collect()
    }

    #[test]
    fn ring_order_follows_last_recent_then_popular() {
        let mut targets = conversion::targets("png");
        targets.iter_mut().for_each(|t| t.available = true);
        let mut st = Settings::default();
        // nothing remembered: the registry's popular list for PNG
        let order = ids(ring_order(&targets, Some("png"), 1, &st));
        assert_eq!(&order[..3], &["jpg", "webp", "pdf"]);
        assert_eq!(order.len(), targets.len(), "every target appears once");
        // last format for PNG first, then recently used ones
        st.last_format.insert("png".into(), "bmp".into());
        st.recent_formats = vec!["gif".into(), "bmp".into(), "mp3".into()];
        assert_eq!(&ids(ring_order(&targets, Some("png"), 1, &st))[..3], &["bmp", "gif", "jpg"]);
        // "remember last format" off: recents still lead, but not the per-type choice
        st.remember_last_format = false;
        assert_eq!(&ids(ring_order(&targets, Some("png"), 1, &st))[..2], &["gif", "bmp"]);
    }

    #[test]
    fn ring_order_skips_unavailable_targets() {
        let mut targets = conversion::targets("png");
        targets.iter_mut().for_each(|t| t.available = t.id != "jpg");
        let order = ids(ring_order(&targets, Some("png"), 1, &Settings::default()));
        assert!(!order.contains(&"jpg"));
        assert_eq!(order[0], "webp");
    }

    #[test]
    fn mixed_selection_keeps_common_targets_only() {
        let t = common_targets(&["png".into(), "jpg".into()]);
        assert!(t.iter().any(|x| x.id == "pdf"));
        assert!(t.iter().all(|x| x.id != "png" && x.id != "jpg"));
        let t = common_targets(&["png".into(), "mp3".into()]);
        assert!(t.is_empty());
    }
}
