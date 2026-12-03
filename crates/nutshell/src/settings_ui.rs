//! Settings & history window controller.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use nutshell_core::branding;
use nutshell_core::conversion::output::Collision;
use nutshell_core::conversion::tools::{self, PackageManager};
use nutshell_core::history::Status;
use nutshell_core::settings::{Settings, Theme as ThemePref};
use nutshell_core::updater::{self, InstallMethod, UpdateInfo};
use nutshell_platform::selection;
use nutshell_platform::shortcut::Backend;
use slint::winit_030::{winit::event::WindowEvent, EventResult, WinitWindowAccessor};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::app::{on_ui, with_app, App};
use crate::util::{file_name, relative_time, tildify};
use crate::palette::{self, Banner, Family};
use crate::{ConflictRow, HistoryRow, Prefs, SettingsWindow, Theme, ToolRow};

const HISTORY_PAGE: u32 = 50;
/// Conversions shown on the home view when the search matches them.
const FOUND: u32 = 6;
const UPDATE_INTERVAL: Duration = Duration::from_secs(6 * 3600);

#[derive(Default)]
pub struct UpdateState {
    pub info: Option<UpdateInfo>,
    pub busy: bool,
    pub last_check: Option<Instant>,
    pub notified: Option<String>,
    /// A newer version installed over the running one: only a restart is missing.
    pub installed: Option<String>,
    /// Polls for the installer to finish after an update was handed to it.
    install_watch: Option<slint::Timer>,
    history_shown: u32,
    /// Text typed into the History search box.
    history_query: String,
    /// Text typed into the home view's search field.
    palette_query: String,
    /// Conversion engines installed / known, for the home view.
    tools: (usize, usize),
}

fn s(v: impl Into<SharedString>) -> SharedString {
    v.into()
}

pub fn show(app: &Rc<App>, tab: &str, token: &str) {
    let tab = match tab {
        "overview" | "general" | "shortcut" | "conversion" | "dependencies" | "history" | "about" => tab,
        _ => "overview",
    };
    if app.settings_win.borrow().is_none() {
        match SettingsWindow::new() {
            Ok(w) => {
                wire(app, &w);
                *app.settings_win.borrow_mut() = Some(w);
            }
            Err(e) => {
                log::error!("settings window: {e}");
                return;
            }
        }
    }
    crate::app::apply_theme(app);
    load_prefs(app);
    refresh_shortcut(app);
    refresh_dependencies(app);
    {
        let mut up = app.updates.borrow_mut();
        up.history_shown = HISTORY_PAGE;
        up.history_query.clear();
        up.palette_query.clear();
    }
    with_win(app, |w| {
        let p = w.global::<Prefs>();
        p.set_history_query(s(""));
        p.set_palette_query(s(""));
    });
    refresh_history(app);
    refresh_about(app);
    check_installed(app);
    let binding = app.settings_win.borrow();
    let w = binding.as_ref().unwrap();
    w.set_tab(s(tab));
    w.invoke_scroll_top();
    crate::app::show_window(w.window(), token, false);
}

fn with_win(app: &Rc<App>, f: impl FnOnce(&SettingsWindow)) {
    if let Some(w) = app.settings_win.borrow().as_ref() {
        f(w);
    }
}

fn later(f: impl FnOnce(&Rc<App>) + 'static) {
    slint::Timer::single_shot(Duration::ZERO, move || {
        with_app(|a| f(a));
    });
}

fn wire(app: &Rc<App>, w: &SettingsWindow) {
    w.global::<Theme>().set_dark(crate::app::resolved_dark(app));
    // For the shortcut recorder. Not on macOS, where Slint's `meta` is Control.
    w.window().on_winit_window_event(|_, event| {
        if let WindowEvent::ModifiersChanged(m) = event {
            let held = !cfg!(target_os = "macos") && m.state().super_key();
            with_app(|app| crate::shortcut::set_super_held(app, held));
        }
        EventResult::Propagate
    });
    let p = w.global::<Prefs>();
    p.on_save(|| later(save));
    p.on_choose_output_folder(|| later(choose_output_folder));
    p.on_start_recording(|| {
        later(|app| {
            crate::shortcut::start_recording(app);
            refresh_shortcut(app);
        })
    });
    p.on_record_key(|text, ctrl, alt, shift, meta| {
        with_app(|app| {
            let done = crate::shortcut::record_key(app, &text, ctrl, alt, shift, meta);
            later(refresh_shortcut);
            done
        })
        .unwrap_or(false)
    });
    p.on_cancel_recording(|| {
        later(|app| {
            crate::shortcut::cancel_recording(app);
            refresh_shortcut(app);
        })
    });
    p.on_reset_shortcut(|| {
        later(|app| {
            crate::shortcut::reset(app);
            refresh_shortcut(app);
        })
    });
    p.on_refresh_dependencies(|| {
        later(|app| {
            tools::refresh();
            refresh_dependencies(app);
        })
    });
    p.on_install_integration(|| {
        later(|app| {
            let msg = selection::install_integration();
            if let Err(e) = &msg {
                log::warn!("integration: {e}");
            }
            refresh_dependencies(app);
            if let Err(e) = msg {
                with_win(app, |w| w.global::<Prefs>().set_fm_message(s(format!("Couldn't set it up: {e}"))));
            }
        })
    });
    p.on_restart_file_manager(|| {
        later(|app| {
            if let Err(e) = selection::restart_file_manager() {
                log::warn!("restart file manager: {e}");
            }
            // give it a moment to come back and report in
            slint::Timer::single_shot(Duration::from_secs(3), || {
                with_app(refresh_dependencies);
            });
            refresh_dependencies(app);
        })
    });
    p.on_history_open(|path| nutshell_platform::desktop::open(Path::new(path.as_str())));
    p.on_history_reveal(|path| nutshell_platform::desktop::reveal(Path::new(path.as_str())));
    p.on_history_delete(|id| {
        later(move |app| {
            if let Some(h) = app.history.lock().unwrap().as_ref() {
                let _ = h.delete(id as i64);
            }
            refresh_history(app);
        })
    });
    p.on_history_clear(|| {
        later(|app| {
            if let Some(h) = app.history.lock().unwrap().as_ref() {
                let _ = h.clear();
            }
            refresh_history(app);
        })
    });
    p.on_history_search(|query| {
        later(move |app| {
            {
                let mut up = app.updates.borrow_mut();
                up.history_query = query.trim().to_string();
                up.history_shown = HISTORY_PAGE;
            }
            refresh_history(app);
        })
    });
    p.on_palette_search(|query| {
        later(move |app| {
            app.updates.borrow_mut().palette_query = query.trim().to_string();
            refresh_palette(app);
        })
    });
    p.on_palette_run(|action, arg| later(move |app| palette_run(app, &action, &arg)));
    p.on_history_more(|| {
        later(|app| {
            app.updates.borrow_mut().history_shown += HISTORY_PAGE;
            refresh_history(app);
        })
    });
    p.on_check_for_updates(|| later(|app| check_updates(app, true)));
    p.on_install_update(|| later(install_update));
    p.on_restart_app(|| later(restart));
    p.on_copy_diagnostics(|| later(copy_diagnostics));
    p.on_toggle_thunar(|| later(toggle_thunar));
    p.on_open_log_folder(|| {
        let dir = nutshell_core::diagnostics::log_dir();
        let _ = std::fs::create_dir_all(&dir);
        nutshell_platform::desktop::open(&dir);
    });
    p.on_open_url(|url| {
        nutshell_platform::desktop::open_url(&url);
    });
    p.on_convert_files(|| {
        later(|app| {
            crate::popup::open_empty(app, None, "");
        })
    });
    p.on_quit(|| later(crate::app::quit));

    let weak = w.as_weak();
    w.window().on_close_requested(move || {
        if let Some(w) = weak.upgrade() {
            if w.global::<Prefs>().get_recording() {
                later(crate::shortcut::cancel_recording);
            }
        }
        later(|app| {
            slint::Timer::single_shot(Duration::from_millis(50), {
                let app = app.clone();
                move || crate::app::maybe_quit(&app)
            });
        });
        slint::CloseRequestResponse::HideWindow
    });
}

// ---------------------------------------------------------------------------
// general / conversion

fn load_prefs(app: &Rc<App>) {
    let st = app.settings.borrow().clone();
    with_win(app, |w| {
        let p = w.global::<Prefs>();
        p.set_launch_on_startup(st.launch_on_startup);
        p.set_keep_running(st.keep_running);
        p.set_notifications(st.notifications);
        p.set_theme(s(match st.theme {
            ThemePref::System => "system",
            ThemePref::Light => "light",
            ThemePref::Dark => "dark",
        }));
        p.set_output_mode(s(if st.output_dir.is_some() { "folder" } else { "beside" }));
        p.set_output_folder(s(st.output_dir.as_deref().map(tildify).unwrap_or_default()));
        p.set_remember_last_format(st.remember_last_format);
        p.set_check_updates(st.check_updates);
        p.set_image_quality(st.image_quality as f32);
        p.set_pdf_page_size(s(st.pdf_page_size.as_str()));
        p.set_raster_dpi(s(st.raster_dpi.to_string()));
        p.set_collision(s(match st.collision {
            Collision::KeepBoth => "keepBoth",
            Collision::Overwrite => "overwrite",
        }));
        p.set_history_enabled(st.history_enabled);
        p.set_history_limit(s(match st.history_limit {
            0..=100 => "100",
            101..=500 => "500",
            _ => "2000",
        }));
        p.set_version(s(updater::CURRENT_VERSION));
        p.set_repository(s(branding::REPOSITORY));
        p.set_author_url(s(branding::AUTHOR_URL));
    });
}

fn save(app: &Rc<App>) {
    let Some(next) = app.settings_win.borrow().as_ref().map(|w| {
        let p = w.global::<Prefs>();
        let mut n: Settings = app.settings.borrow().clone();
        n.launch_on_startup = p.get_launch_on_startup();
        n.keep_running = p.get_keep_running();
        n.notifications = p.get_notifications();
        n.theme = match p.get_theme().as_str() {
            "light" => ThemePref::Light,
            "dark" => ThemePref::Dark,
            _ => ThemePref::System,
        };
        if p.get_output_mode() == "beside" {
            n.output_dir = None;
        }
        n.remember_last_format = p.get_remember_last_format();
        n.check_updates = p.get_check_updates();
        n.image_quality = p.get_image_quality().round().clamp(10.0, 100.0) as u8;
        n.pdf_page_size = p.get_pdf_page_size().to_string();
        n.raster_dpi = p.get_raster_dpi().parse().unwrap_or(150);
        n.collision = if p.get_collision() == "overwrite" { Collision::Overwrite } else { Collision::KeepBoth };
        n.history_enabled = p.get_history_enabled();
        n.history_limit = p.get_history_limit().parse().unwrap_or(500);
        n.sanitize()
    }) else {
        return;
    };
    let prev = app.settings.replace(next.clone());
    crate::app::save_settings(app, &next);

    if prev.launch_on_startup != next.launch_on_startup {
        crate::app::sync_autostart(app);
    }
    if prev.theme != next.theme {
        crate::app::apply_theme(app);
    }
    if prev.keep_running != next.keep_running {
        crate::app::sync_tray(app);
    }
    if prev.history_limit != next.history_limit {
        if let Some(h) = app.history.lock().unwrap().as_ref() {
            let _ = h.prune(next.history_limit);
        }
        refresh_history(app);
    }
    if prev.check_updates != next.check_updates && next.check_updates {
        check_updates(app, false);
    }
    refresh_palette(app);
}

fn choose_output_folder(app: &Rc<App>) {
    let start = app.settings.borrow().output_dir.clone().or_else(dirs::home_dir);
    std::thread::spawn(move || {
        let mut dlg = rfd::FileDialog::new().set_title("Save converted files to");
        if let Some(d) = start {
            dlg = dlg.set_directory(d);
        }
        let picked = dlg.pick_folder();
        on_ui(move |app| {
            {
                let mut st = app.settings.borrow_mut();
                if let Some(dir) = picked {
                    st.output_dir = Some(dir);
                }
                let snapshot = st.clone();
                drop(st);
                crate::app::save_settings(app, &snapshot);
            }
            load_prefs(app);
            refresh_palette(app);
        });
    });
}

// ---------------------------------------------------------------------------
// shortcut

pub fn refresh_shortcut(app: &Rc<App>) {
    let conflicts = crate::shortcut::conflicts(app);
    let label = crate::shortcut::backend_label(app);
    let shortcut = app.settings.borrow().shortcut.clone();
    let st = app.shortcut.borrow();
    let manual = st.backend == Backend::Manual;
    let env_text = format!(
        "{} · {} session",
        if app.env.desktop.is_empty() { app.env.os.to_string() } else { app.env.desktop.replace(':', " / ") },
        match app.env.session.as_str() {
            "wayland" => "Wayland",
            "x11" => "X11",
            "windows" => "Windows",
            other => other,
        }
    );
    with_win(app, |w| {
        let p = w.global::<Prefs>();
        p.set_shortcut(s(shortcut.as_str()));
        p.set_shortcut_keys(ModelRc::new(VecModel::from(
            shortcut.split('+').filter(|k| !k.is_empty()).map(s).collect::<Vec<SharedString>>(),
        )));
        p.set_recording(st.recording);
        p.set_recorded(s(st.partial.as_str()));
        p.set_record_error(s(st.record_error.clone().unwrap_or_default()));
        p.set_shortcut_backend(s(label));
        p.set_shortcut_ok(st.ok);
        p.set_shortcut_message(s(if st.ok { String::new() } else { st.message.clone().unwrap_or_default() }));
        p.set_conflicts(ModelRc::new(VecModel::from(
            conflicts
                .iter()
                .map(|c| ConflictRow { source: s(c.source.as_str()), action: s(c.action.as_str()), system: c.kind == "system" })
                .collect::<Vec<_>>(),
        )));
        p.set_manual_mode(manual);
        p.set_manual_command(s(crate::shortcut::invoke_command()));
        p.set_environment(s(env_text));
    });
    if let Some(t) = app.tray.borrow().as_ref() {
        t.set_shortcut(s(shortcut));
    }
    drop(st);
    refresh_palette(app);
}

// ---------------------------------------------------------------------------
// dependencies

pub fn refresh_dependencies(app: &Rc<App>) {
    with_win(app, |w| w.global::<Prefs>().set_deps_busy(true));
    // `tools::status_all` runs `--version` on each tool: keep it off the UI thread.
    app.rt.spawn_blocking(|| {
        let (pm, tools) = tools::status_all();
        let integration = selection::integration_status();
        on_ui(move |app| {
            let missing: Vec<_> = tools.iter().filter(|t| !t.installed).collect();
            let install_all = match pm {
                PackageManager::Apt | PackageManager::Dnf | PackageManager::Pacman if missing.len() > 1 => {
                    let pkgs: Vec<&str> = missing
                        .iter()
                        .flat_map(|t| match pm {
                            PackageManager::Apt => t.id.apt_packages(),
                            PackageManager::Dnf => t.id.dnf_packages(),
                            _ => t.id.pacman_packages(),
                        })
                        .copied()
                        .collect();
                    match pm {
                        PackageManager::Apt => format!("sudo apt install {}", pkgs.join(" ")),
                        PackageManager::Dnf => format!("sudo dnf install {}", pkgs.join(" ")),
                        _ => format!("sudo pacman -S {}", pkgs.join(" ")),
                    }
                }
                _ if missing.len() > 1 => missing.iter().filter_map(|t| t.install_command.clone()).collect::<Vec<_>>().join("\n"),
                _ => String::new(),
            };
            let rows: Vec<ToolRow> = tools
                .iter()
                .map(|t| ToolRow {
                    name: s(t.name),
                    installed: t.installed,
                    version: s(t.version.clone().unwrap_or_default()),
                    path: s(t.path.clone().unwrap_or_default()),
                    command: s(t.install_command.clone().unwrap_or_default()),
                    routes: t.routes as i32,
                    examples: s(t.examples.join(", ")),
                })
                .collect();
            let shortcut = app.settings.borrow().shortcut.clone();
            let fm_message = if integration.file_manager.is_empty() {
                "Selection detection isn't available for this file manager yet. You can still open files with Nutshell or choose them in the panel.".to_string()
            } else if !integration.prerequisites {
                format!("{} needs an extra package before Nutshell can see your selection:", integration.file_manager)
            } else if integration.active {
                format!("Select files in {} and press {shortcut}. The right-click menu also has “Convert with Nutshell…”.", integration.file_manager)
            } else if integration.installed.is_some() && integration.running {
                format!("Restart {} to load the integration. This closes its open windows.", integration.file_manager)
            } else if integration.installed.is_some() {
                format!("Installed. It activates the next time {} starts.", integration.file_manager)
            } else {
                format!("Lets the shortcut see which files are selected in {} and adds “Convert with Nutshell…” to its right-click menu.", integration.file_manager)
            };
            with_win(app, |w| {
                let p = w.global::<Prefs>();
                p.set_deps_busy(false);
                p.set_tools_ready(tools.iter().filter(|t| t.installed).count() as i32);
                app.updates.borrow_mut().tools = (tools.iter().filter(|t| t.installed).count(), tools.len());
                p.set_tools(ModelRc::new(VecModel::from(rows)));
                p.set_install_all(s(install_all));
                p.set_package_manager(s(format!("{pm:?}")));
                p.set_fm_name(s(if integration.file_manager.is_empty() { "File manager" } else { integration.file_manager }));
                p.set_fm_installed(integration.file_manager_installed);
                p.set_fm_prerequisites(integration.prerequisites);
                p.set_fm_prerequisite_hint(s(integration
                    .prerequisite_hint
                    .clone()
                    .map(|h| if cfg!(target_os = "linux") { format!("sudo apt install {h}") } else { h })
                    .unwrap_or_default()));
                p.set_fm_installed_where(s(integration.installed.unwrap_or("")));
                #[cfg(target_os = "linux")]
                {
                    use nutshell_platform::linux::thunar;
                    p.set_thunar_installed(thunar::installed());
                    p.set_thunar_added(thunar::has_action());
                }
                p.set_fm_active(integration.active);
                p.set_fm_running(integration.running);
                p.set_fm_can_restart(cfg!(target_os = "linux") && integration.running);
                p.set_fm_message(s(fm_message));
            });
            refresh_palette(app);
        });
    });
}

// ---------------------------------------------------------------------------
// history

pub fn refresh_history(app: &Rc<App>) {
    if app.settings_win.borrow().is_none() {
        return;
    }
    let (shown, query) = {
        let up = app.updates.borrow();
        (up.history_shown.max(HISTORY_PAGE), up.history_query.clone())
    };
    let (entries, matches, total) = {
        let guard = app.history.lock().unwrap();
        match guard.as_ref() {
            Some(h) => (
                h.search(&query, shown, 0).unwrap_or_default(),
                h.count_matching(&query).unwrap_or(0),
                h.count().unwrap_or(0),
            ),
            None => (vec![], 0, 0),
        }
    };
    let now = chrono::Local::now();
    let rows: Vec<HistoryRow> = entries.iter().map(|e| history_row(e, now)).collect();
    let more = (rows.len() as u32) < matches;
    with_win(app, |w| {
        let p = w.global::<Prefs>();
        p.set_history(ModelRc::new(VecModel::from(rows)));
        p.set_history_total(total as i32);
        p.set_history_matches(matches as i32);
        p.set_history_has_more(more);
    });
    refresh_palette(app);
}

fn history_row(e: &nutshell_core::history::Entry, now: chrono::DateTime<chrono::Local>) -> HistoryRow {
    let when = chrono::DateTime::parse_from_rfc3339(&e.created_at)
        .map(|t| t.with_timezone(&chrono::Local))
        .ok();
    let output: Option<PathBuf> = e.folder.clone().or_else(|| e.outputs.first().cloned()).filter(|p| p.exists());
    let route = match nutshell_core::conversion::registry::Op::from_id(&e.to_format) {
        Some(op) => format!("{} · {}", e.from_format.to_uppercase(), op.label()),
        None => format!("{} → {}", e.from_format.to_uppercase(), e.to_format.to_uppercase()),
    };
    HistoryRow {
        id: e.id as i32,
        when: s(when.map(|t| relative_time(t, now)).unwrap_or_default()),
        when_full: s(when.map(|t| t.format("%c").to_string()).unwrap_or_default()),
        name: s(if e.input_name.is_empty() { file_name(&e.input_path) } else { e.input_name.clone() }),
        input: s(e.input_path.display().to_string()),
        route: s(match (&e.status, output.as_ref()) {
            (Status::Success, Some(o)) if e.folder.is_some() => format!("{route} · {} files in “{}”", e.outputs.len(), file_name(o)),
            (Status::Success, Some(o)) => format!("{route} · {}", file_name(o)),
            (Status::Success, None) => format!("{route} · output moved or deleted"),
            _ => route,
        }),
        ok: e.status == Status::Success,
        cancelled: e.status == Status::Cancelled,
        detail: s(match e.status {
            Status::Cancelled => "Cancelled".to_string(),
            _ => e.error.clone().unwrap_or_default(),
        }),
        has_output: output.is_some(),
        output: s(output.map(|p| p.display().to_string()).unwrap_or_default()),
    }
}

/// Format families for the home view, counted from the format registry.
/// Media is split into audio and video by MIME type.
pub fn format_families() -> Vec<Family> {
    use nutshell_core::conversion::registry::ROUTES;
    use nutshell_core::formats::{Category, Format, FORMATS};
    type InGroup = fn(&Format) -> bool;
    let groups: [(&'static str, &'static str, InGroup); 6] = [
        ("Documents", "document", |f| f.category == Category::Document),
        ("Images", "image", |f| f.category == Category::Image),
        ("Spreadsheets", "sheet", |f| f.category == Category::Spreadsheet),
        ("Presentations", "slides", |f| f.category == Category::Presentation),
        ("Audio", "audio", |f| f.category == Category::Media && f.mime.starts_with("audio/")),
        ("Video", "video", |f| f.category == Category::Media && f.mime.starts_with("video/")),
    ];
    groups
        .iter()
        .map(|&(name, icon, in_group)| {
            let formats: Vec<_> = FORMATS.iter().filter(|f| in_group(f)).collect();
            Family {
                name,
                icon,
                routes: ROUTES.iter().filter(|r| formats.iter().any(|f| f.id == r.from)).count(),
                examples: formats.iter().take(5).map(|f| f.label).collect::<Vec<_>>().join(" · "),
            }
        })
        .collect()
}

/// Rebuild the home view's list from the current state and query.
pub fn refresh_palette(app: &Rc<App>) {
    if app.settings_win.borrow().is_none() {
        return;
    }
    let query = app.updates.borrow().palette_query.clone();
    let (found, total) = {
        let guard = app.history.lock().unwrap();
        match guard.as_ref() {
            Some(h) => (
                if query.is_empty() { vec![] } else { h.search(&query, FOUND, 0).unwrap_or_default() },
                h.count().unwrap_or(0),
            ),
            None => (vec![], 0),
        }
    };
    let now = chrono::Local::now();
    let found: Vec<HistoryRow> = found.iter().map(|e| history_row(e, now)).collect();
    let settings = app.settings.borrow().clone();
    let output_folder = settings.output_dir.as_deref().map(tildify).unwrap_or_default();
    let banner = {
        let up = app.updates.borrow();
        match (&up.installed, &up.info) {
            (Some(v), _) => Banner::Restart { installed: v.clone() },
            (None, Some(i)) if i.available => Banner::Update { latest: i.latest.clone(), current: i.current.clone() },
            _ if !app.shortcut.borrow().ok && app.shortcut.borrow().backend != Backend::Manual => Banner::Shortcut,
            _ => Banner::None,
        }
    };
    let families = format_families();
    let ctx = palette::Ctx {
        version: updater::CURRENT_VERSION,
        shortcut: &settings.shortcut,
        banner,
        found: &found,
        history_total: total,
        tools: app.updates.borrow().tools,
        settings: &settings,
        output_folder: &output_folder,
        families: &families,
        repository: branding::REPOSITORY,
        author_url: branding::AUTHOR_URL,
    };
    let items = palette::items(&ctx, &query);
    with_win(app, |w| w.global::<Prefs>().set_palette(ModelRc::new(VecModel::from(items))));
}

/// Run a command picked on the home view (pages are opened by the UI itself).
fn palette_run(app: &Rc<App>, action: &str, arg: &str) {
    match action {
        "convert" => crate::popup::open_empty(app, None, ""),
        "open" => nutshell_platform::desktop::open(Path::new(arg)),
        "url" => {
            nutshell_platform::desktop::open_url(arg);
        }
        "update" => {
            let available = app.updates.borrow().info.as_ref().is_some_and(|i| i.available) || app.updates.borrow().installed.is_some();
            if available {
                install_update(app);
            } else {
                with_win(app, |w| w.set_tab(s("about")));
                check_updates(app, true);
            }
        }
        "restart" => restart(app),
        "quit" => crate::app::quit(app),
        "reset-shortcut" => {
            crate::shortcut::reset(app);
            refresh_shortcut(app);
        }
        other => log::warn!("unknown palette action {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// about & updates

/// Add or remove our action in Thunar's right-click menu.
fn toggle_thunar(app: &Rc<App>) {
    #[cfg(target_os = "linux")]
    {
        use nutshell_core::conversion::registry::ROUTES;
        use nutshell_core::formats::FORMATS;
        use nutshell_platform::linux::thunar;
        let res = if thunar::has_action() {
            thunar::remove_action()
        } else {
            let exts: Vec<&str> =
                FORMATS.iter().filter(|f| ROUTES.iter().any(|r| r.from == f.id)).flat_map(|f| f.extensions.iter().copied()).collect();
            thunar::add_action(&exts)
        };
        if let Err(e) = res {
            log::warn!("Thunar action: {e}");
        }
        with_win(app, |w| w.global::<Prefs>().set_thunar_added(thunar::has_action()));
    }
    #[cfg(not(target_os = "linux"))]
    let _ = app;
}

/// Build the diagnostic report off the UI thread (it asks each tool for its
/// version), then hand it to the About page, which copies it.
fn copy_diagnostics(app: &Rc<App>) {
    with_win(app, |w| w.global::<Prefs>().set_diagnostics_status(s("Collecting…")));
    app.rt.spawn_blocking(|| {
        let st = selection::integration_status();
        let fm = if st.file_manager.is_empty() {
            "none".to_string()
        } else {
            format!("{} (integration {}, {})", st.file_manager, st.installed.unwrap_or("not installed"), if st.active { "active" } else { "not active" })
        };
        let report = nutshell_core::diagnostics::report(&[("File manager".into(), fm)]);
        on_ui(move |app| {
            with_win(app, |w| {
                let p = w.global::<Prefs>();
                p.set_diagnostics(s(report));
                p.set_diagnostics_serial(p.get_diagnostics_serial() + 1);
                p.set_diagnostics_status(s("Copied. Paste it into your bug report; it may include file names."));
            });
        });
    });
}

fn method_label(m: InstallMethod) -> &'static str {
    match m {
        InstallMethod::Apt => "installed from the APT repository",
        InstallMethod::Deb => "installed from a .deb package",
        InstallMethod::Installer => "installed with the Windows installer",
        InstallMethod::Dev => "development build",
    }
}

fn refresh_about(app: &Rc<App>) {
    let up = app.updates.borrow();
    let method = updater::install_method();
    let (status, available, button, notes) = match &up.info {
        _ if up.installed.is_some() => (
            format!(
                "Nutshell {} is installed. Restart Nutshell to start using it (this window is still running {}).",
                up.installed.as_deref().unwrap_or_default(),
                updater::CURRENT_VERSION
            ),
            true,
            "Restart Now".to_string(),
            String::new(),
        ),
        _ if up.busy => ("Checking…".to_string(), false, "Check for Updates".to_string(), String::new()),
        Some(i) if i.available => (
            format!("Nutshell {} is available (you have {}).", i.latest, i.current),
            true,
            match i.method {
                InstallMethod::Apt => "Open Software Updater".to_string(),
                InstallMethod::Dev => "View Release".to_string(),
                _ if i.artifact.is_some() => "Download & Install".to_string(),
                _ => "View Release".to_string(),
            },
            i.notes.chars().take(600).collect(),
        ),
        Some(_) => ("You're on the latest version.".to_string(), false, "Check for Updates".to_string(), String::new()),
        None => (
            app.updates.borrow().notified.clone().unwrap_or_else(|| "Not checked yet.".into()),
            false,
            "Check for Updates".to_string(),
            String::new(),
        ),
    };
    with_win(app, |w| {
        let p = w.global::<Prefs>();
        p.set_install_method(s(method_label(method)));
        p.set_update_status(s(status));
        p.set_update_available(available);
        p.set_update_button(s(button));
        p.set_update_notes(s(notes));
        p.set_update_busy(up.busy);
        p.set_restart_pending(up.installed.is_some());
    });
    drop(up);
    refresh_palette(app);
}

/// Is a newer version installed on disk than the one running? Runs
/// `nutshell --version` on the installed program, off the UI thread.
fn check_installed(app: &Rc<App>) {
    app.rt.spawn_blocking(|| {
        let installed = updater::restart_pending(&nutshell_platform::launcher_path());
        on_ui(move |app| {
            let found = installed.is_some();
            let changed = app.updates.borrow().installed != installed;
            if changed {
                if let Some(v) = &installed {
                    log::info!("Nutshell {v} is installed; restart pending");
                }
                app.updates.borrow_mut().installed = installed;
                refresh_about(app);
            }
            if found {
                app.updates.borrow_mut().install_watch = None;
            }
        });
    });
}

/// After handing an update to the system installer, look every few seconds
/// (for up to 20 minutes) for the new version to appear on disk.
fn watch_for_install(app: &Rc<App>) {
    let timer = slint::Timer::default();
    let started = Instant::now();
    timer.start(slint::TimerMode::Repeated, Duration::from_secs(3), move || {
        with_app(|app| {
            if started.elapsed() > Duration::from_secs(20 * 60) {
                app.updates.borrow_mut().install_watch = None;
            } else {
                check_installed(app);
            }
        });
    });
    app.updates.borrow_mut().install_watch = Some(timer);
}

/// Start a fresh Nutshell (the installed version) and quit this one. The new
/// process waits for this one to exit before taking over.
fn restart(app: &Rc<App>) {
    let exe = nutshell_platform::launcher_path();
    let mut cmd = std::process::Command::new(&exe);
    cmd.arg(format!("--restart-after={}", std::process::id()));
    if app.settings_win.borrow().as_ref().is_some_and(|w| w.window().is_visible()) {
        cmd.arg("--tab=about");
    } else {
        cmd.arg("--background");
    }
    cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    match cmd.spawn() {
        Ok(_) => {
            log::info!("restarting: {}", exe.display());
            crate::app::quit(app);
        }
        Err(e) => set_status(app, &format!("Couldn't restart Nutshell: {e}. Quit it from the tray and open it again.")),
    }
}

pub fn schedule_update_checks(app: &Rc<App>) {
    let _ = app;
    let timer = Box::leak(Box::new(slint::Timer::default()));
    // first check shortly after start-up, then periodically
    slint::Timer::single_shot(Duration::from_secs(20), || {
        with_app(|app| check_updates(app, false));
    });
    timer.start(slint::TimerMode::Repeated, UPDATE_INTERVAL, || {
        with_app(|app| check_updates(app, false));
    });
}

fn check_updates(app: &Rc<App>, manual: bool) {
    if !manual && !app.settings.borrow().check_updates {
        return;
    }
    {
        let mut up = app.updates.borrow_mut();
        if up.busy || (!manual && up.last_check.is_some_and(|t| t.elapsed() < UPDATE_INTERVAL / 2)) {
            return;
        }
        up.busy = true;
    }
    refresh_about(app);
    app.rt.spawn_blocking(move || {
        let res = updater::check();
        on_ui(move |app| {
            {
                let mut up = app.updates.borrow_mut();
                up.busy = false;
                up.last_check = Some(Instant::now());
                match res {
                    Ok(info) => {
                        if info.available && !manual && up.notified.as_deref() != Some(info.latest.as_str()) && app.settings.borrow().notifications {
                            nutshell_platform::desktop::notify(
                                &format!("Nutshell {} is available", info.latest),
                                "Open Settings → About to update.",
                                None,
                                false,
                            );
                            up.notified = Some(info.latest.clone());
                        }
                        up.info = Some(info);
                    }
                    Err(e) => {
                        log::info!("update check: {e}");
                        up.info = None;
                        up.notified = manual.then(|| format!("Couldn't check for updates: {e}"));
                    }
                }
            }
            refresh_about(app);
            check_installed(app);
        });
    });
}

fn install_update(app: &Rc<App>) {
    if app.updates.borrow().installed.is_some() {
        restart(app);
        return;
    }
    let Some(info) = app.updates.borrow().info.clone() else { return };
    match (info.method, info.artifact.clone()) {
        (InstallMethod::Apt, _) => {
            // APT installs update through the system updater, which verifies the repo signature.
            let launched = ["update-manager", "gnome-software"].iter().any(|prog| {
                which::which(prog).is_ok() && {
                    let mut c = std::process::Command::new(prog);
                    if *prog == "gnome-software" {
                        c.arg("--mode=updates");
                    }
                    c.spawn().is_ok()
                }
            });
            if !launched {
                set_status(app, "Run: sudo apt update && sudo apt upgrade");
            }
        }
        (InstallMethod::Dev, _) | (_, None) => {
            nutshell_platform::desktop::open_url(&info.releases_page);
        }
        (_, Some(artifact)) => {
            app.updates.borrow_mut().busy = true;
            with_win(app, |w| {
                let p = w.global::<Prefs>();
                p.set_update_busy(true);
                p.set_update_progress(0.0);
                p.set_update_status(s(format!("Downloading Nutshell {}…", info.latest)));
            });
            let version = info.latest.clone();
            app.rt.spawn_blocking(move || {
                let res = updater::download(&artifact, &version, &updater::updates_dir(), |done, total| {
                    if total > 0 {
                        let f = done as f32 / total as f32;
                        on_ui(move |app| with_win(app, |w| w.global::<Prefs>().set_update_progress(f)));
                    }
                });
                on_ui(move |app| {
                    app.updates.borrow_mut().busy = false;
                    with_win(app, |w| {
                        let p = w.global::<Prefs>();
                        p.set_update_busy(false);
                        p.set_update_progress(-1.0);
                    });
                    match res.map_err(|e| e.to_string()).and_then(|path| nutshell_platform::desktop::open_installer(&path)) {
                        Ok(what) => {
                            set_status(app, &format!("Verified and opened in {what}. Follow its prompts to finish updating."));
                            watch_for_install(app);
                            // The Windows installer can't replace a running nutshell.exe.
                            if cfg!(windows) {
                                crate::app::quit(app);
                            }
                        }
                        Err(e) => set_status(app, &format!("Update failed: {e}")),
                    }
                });
            });
        }
    }
}

fn set_status(app: &Rc<App>, text: &str) {
    with_win(app, |w| w.global::<Prefs>().set_update_status(s(text)));
}
