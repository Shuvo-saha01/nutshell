//! Application shell: owns the windows, settings, history and runtime, and
//! routes requests (command line, other instances, shortcut, tray).

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
#[cfg(not(target_os = "linux"))]
use std::time::Duration;

use nutshell_core::branding;
use nutshell_core::history::History;
use nutshell_core::settings::{self, Settings, Theme as ThemePref};
use nutshell_platform::single_instance::{self, Claim, Request};
use nutshell_platform::{autostart, Environment};
use slint::ComponentHandle;

use crate::cli::Cli;
use crate::{popup, settings_ui, shortcut, PopupWindow, Theme, Tray};

pub struct App {
    pub popup: PopupWindow,
    pub settings_win: RefCell<Option<crate::SettingsWindow>>,
    pub tray: RefCell<Option<Tray>>,
    pub settings: RefCell<Settings>,
    pub settings_path: PathBuf,
    pub history: Arc<Mutex<Option<History>>>,
    pub rt: tokio::runtime::Runtime,
    pub env: Environment,
    pub system_dark: Cell<bool>,
    pub session: RefCell<popup::Session>,
    pub shortcut: RefCell<shortcut::State>,
    pub updates: RefCell<settings_ui::UpdateState>,
    pub quitting: Cell<bool>,
}

thread_local! {
    static APP: RefCell<Option<Rc<App>>> = const { RefCell::new(None) };
}

/// Run `f` with the app (UI thread only).
pub fn with_app<R>(f: impl FnOnce(&Rc<App>) -> R) -> Option<R> {
    let app = APP.with(|a| a.borrow().clone());
    app.map(|a| f(&a))
}

/// Run `f` on the UI thread with the app; callable from any thread.
pub fn on_ui(f: impl FnOnce(&Rc<App>) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || {
        with_app(|a| f(a));
    });
}

pub fn run(cli: Cli, token: String) -> Result<(), Box<dyn std::error::Error>> {
    // Become the primary instance (or hand the request over and exit).
    let req = Request { args: std::env::args().skip(1).collect(), activation_token: token.clone(), cwd: std::env::current_dir().ok() };
    match single_instance::claim(&req, |r: Request| on_ui(move |app| handle_request(app, r))) {
        Ok(Claim::Forwarded) => return Ok(()),
        Ok(Claim::Primary) => {}
        Err(e) => log::warn!("single-instance socket unavailable ({e}); continuing without it"),
    }

    init_backend()?;
    slint::set_xdg_app_id(branding::APP_ID)?;

    let settings_path = settings::default_path();
    let settings = settings::load_from(&settings_path);
    let history = match History::open(&nutshell_core::history::default_path()) {
        Ok(h) => Some(h),
        Err(e) => {
            log::error!("history unavailable: {e}");
            None
        }
    };
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("nutshell-worker").enable_all().build()?;
    rt.spawn_blocking(nutshell_core::conversion::sweep_scratch);

    let env = nutshell_platform::environment();
    let app = Rc::new(App {
        popup: PopupWindow::new()?,
        settings_win: RefCell::new(None),
        tray: RefCell::new(None),
        settings: RefCell::new(settings),
        settings_path,
        history: Arc::new(Mutex::new(history)),
        rt,
        system_dark: Cell::new(nutshell_platform::desktop::prefers_dark()),
        shortcut: RefCell::new(shortcut::State::new(&env)),
        env,
        session: RefCell::new(popup::Session::default()),
        updates: RefCell::new(settings_ui::UpdateState::default()),
        quitting: Cell::new(false),
    });
    APP.with(|a| *a.borrow_mut() = Some(app.clone()));

    popup::wire(&app);
    apply_theme(&app);
    watch_theme();
    sync_tray(&app);
    shortcut::apply_on_startup(&app);
    adopt_autostart(&app);
    #[cfg(target_os = "linux")]
    if let Err(e) = nutshell_platform::linux::nautilus::write_launcher_hint(&nutshell_platform::launcher_path()) {
        log::warn!("launcher hint: {e}");
    }
    settings_ui::schedule_update_checks(&app);

    let first_run = !app.settings_path.exists();
    if first_run {
        let snapshot = app.settings.borrow().clone();
        save_settings(&app, &snapshot);
    }
    handle_cli(&app, cli, &token, first_run);

    slint::run_event_loop_until_quit()?;

    // Shut down: cancel running work, drop windows before the runtime.
    if let Some(job) = &app.session.borrow().job {
        job.cancel();
    }
    shortcut::shutdown(&app);
    APP.with(|a| a.borrow_mut().take());
    Ok(())
}

/// winit with the GPU renderer, falling back to the software renderer where
/// OpenGL isn't available (VMs, remote sessions).
fn init_backend() -> Result<(), slint::PlatformError> {
    if std::env::var_os("SLINT_BACKEND").is_some() {
        return slint::BackendSelector::new().select();
    }
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("femtovg".into())
        .select()
        .or_else(|e| {
            log::warn!("GPU renderer unavailable ({e}); using software rendering");
            slint::BackendSelector::new().backend_name("winit".into()).renderer_name("software".into()).select()
        })
}

fn handle_request(app: &Rc<App>, r: Request) {
    let cli = Cli::parse(&r.args, r.cwd.as_deref());
    log::info!("request from another instance: {cli:?}");
    handle_cli(app, cli, &r.activation_token, false);
}

pub fn handle_cli(app: &Rc<App>, cli: Cli, token: &str, first_run: bool) {
    if cli.invoke {
        popup::open_from_selection(app, token);
    } else if !cli.files.is_empty() {
        popup::open_files(app, cli.files, token);
    } else if cli.settings {
        settings_ui::show(app, cli.tab.as_deref().unwrap_or("overview"), token);
    } else if cli.background && !first_run {
        // stay in the tray
    } else {
        // Plain launch from the app grid, or first run: show settings so the
        // user sees the shortcut and dependency status.
        settings_ui::show(app, if first_run { "shortcut" } else { "overview" }, token);
    }
}

/// Show a window and try to give it focus. On Wayland the compositor only
/// grants focus with a valid activation token from the launcher (GNOME
/// passes one to keybinding commands); Slint re-creates the Wayland surface
/// on each show and picks the token up from the environment.
pub fn show_window(w: &slint::Window, token: &str, maximized: bool) {
    #[cfg(target_os = "linux")]
    if !token.is_empty() {
        // Read (and cleared) by winit when it creates the surface.
        std::env::set_var("XDG_ACTIVATION_TOKEN", token);
        std::env::set_var("DESKTOP_STARTUP_ID", token);
    }
    #[cfg(not(target_os = "linux"))]
    let _ = token;
    if maximized {
        w.set_maximized(true);
    }
    if let Err(e) = w.show() {
        log::error!("can't show window: {e}");
        return;
    }
    if maximized {
        w.set_maximized(true);
    }
    use slint::winit_030::WinitWindowAccessor;
    w.with_winit_window(|ww| ww.focus_window());
}

pub fn save_settings(app: &Rc<App>, s: &Settings) {
    if let Err(e) = settings::save_to(&app.settings_path, s) {
        log::error!("saving settings: {e}");
    }
}

pub fn resolved_dark(app: &Rc<App>) -> bool {
    match app.settings.borrow().theme {
        ThemePref::System => app.system_dark.get(),
        ThemePref::Light => false,
        ThemePref::Dark => true,
    }
}

pub fn apply_theme(app: &Rc<App>) {
    let dark = resolved_dark(app);
    app.popup.global::<Theme>().set_dark(dark);
    if let Some(w) = app.settings_win.borrow().as_ref() {
        w.global::<Theme>().set_dark(dark);
    }
}

fn watch_theme() {
    #[cfg(target_os = "linux")]
    nutshell_platform::linux::desktop::watch_scheme(|dark| {
        on_ui(move |app| {
            app.system_dark.set(dark);
            apply_theme(app);
        })
    });
    #[cfg(not(target_os = "linux"))]
    {
        // No change notification without a window hook; poll cheaply.
        let timer = Box::leak(Box::new(slint::Timer::default()));
        timer.start(slint::TimerMode::Repeated, Duration::from_secs(5), || {
            with_app(|app| {
                let dark = nutshell_platform::desktop::prefers_dark();
                if dark != app.system_dark.get() {
                    app.system_dark.set(dark);
                    apply_theme(app);
                }
            });
        });
    }
}

/// The tray icon exists while Nutshell keeps running in the background.
pub fn sync_tray(app: &Rc<App>) {
    let want = app.settings.borrow().keep_running;
    let mut tray = app.tray.borrow_mut();
    if want && tray.is_none() {
        match Tray::new() {
            Ok(t) => {
                t.set_shortcut(app.settings.borrow().shortcut.clone().into());
                t.on_convert_selection(|| with_app(|app| popup::open_from_selection(app, "")).unwrap_or(()));
                t.on_convert_files(|| {
                    with_app(|app| {
                        popup::open_empty(app, None, "");
                    });
                });
                t.on_open_settings(|tab| with_app(|app| settings_ui::show(app, &tab, "")).unwrap_or(()));
                t.on_quit(|| with_app(quit).unwrap_or(()));
                *tray = Some(t);
            }
            Err(e) => log::warn!("tray unavailable: {e}"),
        }
    } else if !want {
        tray.take();
    }
}

/// The installer (Windows) or the user may have changed the login item
/// outside Nutshell; the real state wins over the stored setting.
fn adopt_autostart(app: &Rc<App>) {
    let actual = autostart::is_enabled();
    let mut st = app.settings.borrow_mut();
    if st.launch_on_startup != actual {
        st.launch_on_startup = actual;
        let snapshot = st.clone();
        drop(st);
        save_settings(app, &snapshot);
    }
}

pub fn sync_autostart(app: &Rc<App>) {
    let want = app.settings.borrow().launch_on_startup;
    if autostart::is_enabled() != want {
        if let Err(e) = autostart::set_enabled(want) {
            log::warn!("autostart: {e}");
        }
    }
}

/// Quit when nothing is visible, nothing is running and the user doesn't
/// want Nutshell to stay in the background.
pub fn maybe_quit(app: &Rc<App>) {
    if app.settings.borrow().keep_running || popup::job_running(app) || app.popup.window().is_visible() {
        return;
    }
    if app.settings_win.borrow().as_ref().is_some_and(|w| w.window().is_visible()) {
        return;
    }
    quit(app);
}

pub fn quit(app: &Rc<App>) {
    if app.quitting.replace(true) {
        return;
    }
    if let Some(job) = &app.session.borrow().job {
        job.cancel();
    }
    let _ = slint::quit_event_loop();
}

/// Delete all per-user state (`nutshell --reset`).
pub fn reset_user_data() -> Vec<String> {
    let mut done = vec![];
    let mut rm = |p: PathBuf| {
        let r = if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
        if r.is_ok() {
            done.push(p.display().to_string());
        }
    };
    rm(settings::config_dir());
    if let Some(parent) = nutshell_core::history::default_path().parent() {
        rm(parent.to_path_buf());
    }
    rm(nutshell_core::conversion::scratch_root().parent().map(|p| p.to_path_buf()).unwrap_or_default());
    if autostart::is_enabled() && autostart::set_enabled(false).is_ok() {
        done.push("login item".into());
    }
    if nutshell_platform::shortcut::desktop_binding().is_some() && nutshell_platform::shortcut::unregister_desktop().is_ok() {
        done.push("desktop keyboard shortcut".into());
    }
    #[cfg(target_os = "linux")]
    {
        let ext = nutshell_platform::linux::nautilus::user_extension_path();
        if ext.exists() && std::fs::remove_file(&ext).is_ok() {
            done.push(ext.display().to_string());
        }
    }
    done
}
