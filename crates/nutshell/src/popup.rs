//! The conversion popup: what the global shortcut opens.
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
    self, engines, registry::RouteOption, ConvertOptions, Ctx, FileInfo, ItemResult, Progress, Request, TargetInfo,
};
use nutshell_core::formats::{self, Category};
use nutshell_core::history::{NewEntry, Status};
use nutshell_platform::selection::{self, Selection};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use tokio_util::sync::CancellationToken;

use crate::app::{on_ui, App};
use crate::util::{file_name, format_bytes, middle_truncate, plural, tildify};
use crate::{Chip, ConvertState, FileItem, FormatRow, ResultItem};

/// A selection older than this isn't trusted as "what the user means now"
/// unless the file manager reports it as focused.
const FRESH_SELECTION_SECS: f64 = 3600.0;

#[derive(Default)]
pub struct Session {
    /// Increments on every open; async results for older sessions are dropped.
    serial: u64,
    files: Vec<FileInfo>,
    /// Common source format, or None for a mixed selection.
    from: Option<String>,
    targets: Vec<TargetInfo>,
    row_ids: Vec<Option<String>>,
    row_available: Vec<bool>,
    selected: Option<String>,
    sheets: Vec<String>,
    page_count: Option<u32>,
    suggestion: Option<Selection>,
    pub job: Option<CancellationToken>,
    last_request: Option<Request>,
    results: Vec<ItemResult>,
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

    cs.on_search_edited(|text| {
        on_ui_now(move |app| {
            app.popup.global::<ConvertState>().set_picker_open(true);
            rebuild_rows(app, &text, true);
        })
    });
    cs.on_next_index(|cur, dir| crate::app::with_app(|app| next_index(&app.session.borrow(), cur, dir)).unwrap_or(-1));
    cs.on_choose(|id| on_ui_now(move |app| choose(app, &id)));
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
    cs.on_convert_another(|| {
        on_ui_now(|app| {
            app.session.borrow_mut().selected = None;
            let cs = app.popup.global::<ConvertState>();
            cs.set_phase(s("ready"));
            refresh_selection(app);
            cs.set_picker_open(true);
            cs.set_active_index(next_index(&app.session.borrow(), -1, 1));
            app.popup.invoke_focus_search();
        })
    });
    cs.on_retry(|| {
        on_ui_now(|app| {
            let req = app.session.borrow().last_request.clone();
            match req {
                Some(r) => run(app, r),
                None => app.popup.global::<ConvertState>().set_phase(s("ready")),
            }
        })
    });
    cs.on_back(|| on_ui_now(|app| app.popup.global::<ConvertState>().set_phase(s("ready"))));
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
            open_files(app, sel.files, token);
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
    let targets = common_targets(&formats_in);
    let from = (formats_in.len() == 1).then(|| formats_in[0].clone());

    let settings = app.settings.borrow().clone();
    let preselect = from
        .as_ref()
        .filter(|_| settings.remember_last_format)
        .and_then(|f| settings.last_format.get(f).cloned())
        .filter(|id| targets.iter().any(|t| t.id == id && t.available));

    let serial = {
        let mut ses = app.session.borrow_mut();
        ses.serial += 1;
        ses.files = good.clone();
        ses.from = from.clone();
        ses.targets = targets;
        ses.selected = preselect.clone();
        ses.sheets.clear();
        ses.page_count = None;
        ses.suggestion = None;
        ses.last_request = None;
        ses.results.clear();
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
        cs.set_files_title(s(middle_truncate(&f.name, 56)));
        cs.set_files_subtitle(s(format!(
            "{} · {} · {}",
            fmt.map(|x| x.description).unwrap_or("File"),
            format_bytes(f.size),
            f.path.parent().map(tildify).unwrap_or_default()
        )));
    } else {
        let total: u64 = good.iter().map(|f| f.size).sum();
        let kinds: Vec<String> = formats_in.iter().map(|f| f.to_uppercase()).collect();
        cs.set_files_title(s(plural(good.len(), "file", "files")));
        cs.set_files_subtitle(s(format!(
            "{}{} · {}",
            kinds.iter().take(4).cloned().collect::<Vec<_>>().join(", "),
            if kinds.len() > 4 { "…" } else { "" },
            format_bytes(total)
        )));
    }
    let mut warnings = vec![];
    if let Some(m) = good.iter().find(|f| f.mismatch) {
        warnings.push(format!(
            "“{}” is named .{} but is really a {} file — it will be treated as {}.",
            middle_truncate(&m.name, 36),
            m.declared.clone().unwrap_or_default(),
            m.format.clone().unwrap_or_default().to_uppercase(),
            m.format.clone().unwrap_or_default().to_uppercase()
        ));
    }
    if !bad.is_empty() {
        warnings.push(format!(
            "Skipping {}: {}",
            if bad.len() == 1 { format!("“{}”", middle_truncate(&bad[0].name, 36)) } else { plural(bad.len(), "file", "files") },
            bad[0].error.clone().unwrap_or_else(|| "unsupported format".into())
        ));
    }
    cs.set_warning(s(warnings.join("\n")));

    let (popular, available_count, any_target) = {
        let ses = app.session.borrow();
        let pop: Vec<Chip> = from
            .as_deref()
            .map(conversion::registry::popular_for)
            .unwrap_or(&[])
            .iter()
            .filter_map(|id| ses.targets.iter().find(|t| t.id == *id && t.available))
            .take(5)
            .map(|t| Chip { id: s(t.id), label: s(t.label) })
            .collect();
        (pop, ses.targets.iter().filter(|t| t.available).count(), !ses.targets.is_empty())
    };
    cs.set_popular(ModelRc::new(VecModel::from(popular)));
    cs.set_available_count(available_count as i32);
    cs.set_no_targets(s(if !any_target {
        if from.is_none() {
            "These files have no output format in common. Convert them separately.".to_string()
        } else {
            "Nutshell has no conversions for this format yet.".to_string()
        }
    } else if available_count == 0 {
        "Every conversion for this file needs a tool that isn't installed. See Settings → Dependencies.".to_string()
    } else {
        String::new()
    }));

    cs.set_search(s(""));
    rebuild_rows(app, "", false);
    cs.set_phase(s("ready"));
    cs.set_picker_open(preselect.is_none() && available_count > 0);
    if preselect.is_none() {
        cs.set_active_index(next_index(&app.session.borrow(), -1, 1));
    }
    refresh_selection(app);
    present(app, token);

    // Slow probes (sheet names, page counts) off the UI thread.
    if good.len() == 1 {
        let path = good[0].path.clone();
        let fmt = good[0].format.clone().unwrap_or_default();
        load_details(app, serial, path, fmt);
    }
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

fn rebuild_rows(app: &Rc<App>, query: &str, from_search: bool) {
    let recent_ids = app.settings.borrow().recent_formats.clone();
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
        let recent: Vec<&TargetInfo> = recent_ids
            .iter()
            .filter_map(|id| ses.targets.iter().find(|t| t.id == id && t.available))
            .take(3)
            .collect();
        if !recent.is_empty() {
            rows.push(header("Recent"));
            rows.extend(recent.into_iter().map(|t| item(t, true)));
        }
        for cat in CATEGORY_ORDER {
            let mut in_cat: Vec<&TargetInfo> = ses.targets.iter().filter(|t| t.category == cat).collect();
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
    let selected = ses.selected.clone();
    let row_ids = ses.row_ids.clone();
    drop(ses);

    let cs = app.popup.global::<ConvertState>();
    cs.set_rows(ModelRc::new(VecModel::from(rows)));
    let ses = app.session.borrow();
    let active = if from_search && !query.trim().is_empty() {
        next_index(&ses, -1, 1)
    } else {
        // highlight the current choice (not its "Recent" duplicate) if any
        selected
            .and_then(|id| {
                let n = row_ids.iter().filter(|r| r.as_deref() == Some(id.as_str())).count();
                row_ids
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| r.as_deref() == Some(id.as_str()))
                    .nth(if n > 1 { 1 } else { 0 })
                    .map(|(i, _)| i as i32)
            })
            .unwrap_or_else(|| next_index(&ses, -1, 1))
    };
    cs.set_active_index(active);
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

fn choose(app: &Rc<App>, id: &str) {
    let ok = app.session.borrow().targets.iter().any(|t| t.id == id && t.available);
    if !ok {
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
    app.popup.invoke_focus_search();
}

/// Push everything that depends on the selected target into the UI.
fn refresh_selection(app: &Rc<App>) {
    let cs = app.popup.global::<ConvertState>();
    let settings = app.settings.borrow().clone();
    let ses = app.session.borrow();
    let target = ses.selected.as_ref().and_then(|id| ses.targets.iter().find(|t| t.id == id)).cloned();
    match &target {
        Some(t) => {
            cs.set_selected_id(s(t.id));
            cs.set_selected_label(s(t.label));
            cs.set_selected_description(s(t.description));
        }
        None => {
            cs.set_selected_id(s(""));
            cs.set_selected_label(s(""));
            cs.set_selected_description(s(""));
        }
    }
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
    cs.set_page_placeholder(s(match ses.page_count {
        Some(1) => "1 page".to_string(),
        Some(n) if single => format!("All {n} pages"),
        _ => "All pages".to_string(),
    }));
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
    let req = build_request(app);
    let ses = app.session.borrow();
    let settings = app.settings.borrow();

    let label = match (&req, ses.files.len()) {
        (Some(r), 1) => format!("Convert to {}", formats::by_id(&r.to).map(|f| f.label).unwrap_or(&r.to)),
        (Some(r), n) if r.combine => format!("Combine {n} into PDF"),
        (Some(_), n) => format!("Convert {n} files"),
        (None, _) => "Convert".into(),
    };
    cs.set_convert_label(s(label));
    cs.set_can_convert(req.is_some() && range_ok && !ses.files.is_empty());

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
    let to_label = formats::by_id(&req.to).map(|f| f.label).unwrap_or(&req.to).to_string();
    cs.set_running_title(s(if req.inputs.len() == 1 {
        format!("Converting {} to {}", middle_truncate(&file_name(&req.inputs[0]), 40), to_label)
    } else {
        format!("Converting {} to {}", plural(req.inputs.len(), "file", "files"), to_label)
    }));
    cs.set_stage(s("Starting…"));
    cs.set_progress(0.0);
    cs.set_progress_known(false);
    cs.set_phase(s("running"));
    app.popup.invoke_focus_search();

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
    let to_label = formats::by_id(&req.to).map(|f| f.label).unwrap_or(&req.to).to_string();
    let cs = app.popup.global::<ConvertState>();

    if app.session.borrow().serial != serial {
        return;
    }
    app.session.borrow_mut().results = results.clone();

    if cancelled && ok.is_empty() && failed.is_empty() {
        cs.set_phase(s("ready"));
        app.popup.invoke_focus_search();
        if !visible {
            crate::app::maybe_quit(app);
        }
        return;
    }

    if ok.is_empty() {
        let f = failed[0];
        let err = f.error.as_ref().unwrap();
        cs.set_error_title(s(if results.len() == 1 {
            format!("Couldn't convert “{}”", middle_truncate(&file_name(&f.input), 40))
        } else {
            format!("Couldn't convert {}", plural(results.len(), "file", "files"))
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
    let (title, subtitle) = if results.len() == 1 {
        let r = ok[0];
        match (&r.folder, r.outputs.len()) {
            (Some(folder), n) => (
                format!("Converted to {to_label}"),
                format!("{} in “{}”", plural(n, "file", "files"), file_name(folder)),
            ),
            (None, _) => {
                let out = &r.outputs[0];
                let size = std::fs::metadata(out).map(|m| format_bytes(m.len())).unwrap_or_default();
                (
                    format!("Converted to {to_label}"),
                    format!("{} · {} · {}", middle_truncate(&file_name(out), 44), size, out.parent().map(tildify).unwrap_or_default()),
                )
            }
        }
    } else if req.combine && failed.is_empty() {
        let out = outputs.first().map(|p| file_name(p)).unwrap_or_default();
        (format!("Combined {} into one PDF", plural(results.len(), "image", "images")), out)
    } else if failed.is_empty() {
        (
            format!("Converted {} to {to_label}", plural(results.len(), "file", "files")),
            outputs.first().and_then(|p| p.parent()).map(|d| format!("Saved in {}", tildify(d))).unwrap_or_default(),
        )
    } else {
        (
            format!("Converted {} of {}", ok.len(), plural(results.len(), "file", "files")),
            format!("{} couldn't be converted", plural(failed.len(), "file", "files")),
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
    app.popup.invoke_focus_search();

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
        reset_options_if_idle(app);
        popup.invoke_reset_position();
        popup.set_appear(false);
    }
    crate::app::show_window(popup.window(), token, true);
    popup.invoke_focus_search();
    let weak = popup.as_weak();
    slint::Timer::single_shot(Duration::from_millis(16), move || {
        if let Some(p) = weak.upgrade() {
            p.set_appear(true);
        }
    });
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
    slint::Timer::single_shot(Duration::from_millis(130), move || {
        if let Some(p) = weak.upgrade() {
            if !p.get_appear() {
                let _ = p.hide();
                crate::app::with_app(crate::app::maybe_quit);
            }
        }
    });
}

pub fn job_running(app: &Rc<App>) -> bool {
    app.session.borrow().job.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn mixed_selection_keeps_common_targets_only() {
        let t = common_targets(&["png".into(), "jpg".into()]);
        assert!(t.iter().any(|x| x.id == "pdf"));
        assert!(t.iter().all(|x| x.id != "png" && x.id != "jpg"));
        let t = common_targets(&["png".into(), "mp3".into()]);
        assert!(t.is_empty());
    }
}
