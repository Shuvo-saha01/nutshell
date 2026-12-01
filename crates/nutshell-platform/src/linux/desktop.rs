//! freedesktop services: open/reveal via GIO and FileManager1, colour scheme
//! via the Settings portal, package installation via GNOME Software.

use std::ffi::OsStr;
use std::path::Path;

use gio::prelude::*;

fn session() -> Option<gio::DBusConnection> {
    gio::bus_get_sync(gio::BusType::Session, None::<&gio::Cancellable>).ok()
}

fn spawn_detached(program: &str, args: &[&OsStr]) -> bool {
    use std::os::unix::process::CommandExt;
    std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .process_group(0)
        .spawn()
        .is_ok()
}

pub fn open(path: &Path) {
    let uri = gio::File::for_path(path).uri();
    if gio::AppInfo::launch_default_for_uri(&uri, None::<&gio::AppLaunchContext>).is_err() {
        spawn_detached("xdg-open", &[path.as_os_str()]);
    }
}

pub fn open_uri(uri: &str) {
    if gio::AppInfo::launch_default_for_uri(uri, None::<&gio::AppLaunchContext>).is_err() {
        spawn_detached("xdg-open", &[OsStr::new(uri)]);
    }
}

pub fn reveal(path: &Path) {
    let uri = gio::File::for_path(path).uri().to_string();
    let ok = session()
        .map(|c| {
            c.call_sync(
                Some("org.freedesktop.FileManager1"),
                "/org/freedesktop/FileManager1",
                "org.freedesktop.FileManager1",
                "ShowItems",
                Some(&(vec![uri], "").to_variant()),
                None,
                gio::DBusCallFlags::NONE,
                3000,
                None::<&gio::Cancellable>,
            )
            .is_ok()
        })
        .unwrap_or(false);
    if !ok {
        if let Some(parent) = path.parent() {
            open(parent);
        }
    }
}

/// org.freedesktop.appearance color-scheme: 1 = prefer dark, 2 = prefer light.
pub fn portal_prefers_dark() -> Option<bool> {
    let conn = session()?;
    let reply = conn
        .call_sync(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
            "ReadOne",
            Some(&("org.freedesktop.appearance", "color-scheme").to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            1500,
            None::<&gio::Cancellable>,
        )
        .ok()?;
    let v = reply.child_value(0).as_variant()?;
    let scheme = v.get::<u32>().or_else(|| v.as_variant().and_then(|i| i.get::<u32>()))?;
    match scheme {
        1 => Some(true),
        2 => Some(false),
        _ => gtk_theme_is_dark(),
    }
}

fn gtk_theme_is_dark() -> Option<bool> {
    let src = gio::SettingsSchemaSource::default()?;
    src.lookup("org.gnome.desktop.interface", true)?;
    let s = gio::Settings::new("org.gnome.desktop.interface");
    Some(s.string("gtk-theme").to_lowercase().contains("dark"))
}

/// Call `cb(prefers_dark)` whenever the desktop colour scheme changes.
/// Runs its own GLib main loop on a background thread.
pub fn watch_scheme(cb: impl Fn(bool) + Send + 'static) {
    std::thread::Builder::new()
        .name("nutshell-theme".into())
        .spawn(move || {
            let ctx = glib::MainContext::new();
            let _guard = ctx.acquire();
            ctx.with_thread_default(|| {
                let Some(conn) = session() else { return };
                #[allow(deprecated)]
                let _id = conn.signal_subscribe(
                    Some("org.freedesktop.portal.Desktop"),
                    Some("org.freedesktop.portal.Settings"),
                    Some("SettingChanged"),
                    Some("/org/freedesktop/portal/desktop"),
                    None,
                    gio::DBusSignalFlags::NONE,
                    move |_, _, _, _, _, params| {
                        let ns = params.child_value(0).get::<String>().unwrap_or_default();
                        let key = params.child_value(1).get::<String>().unwrap_or_default();
                        if ns == "org.freedesktop.appearance" && key == "color-scheme" {
                            let v = params.child_value(2);
                            let inner = v.as_variant().unwrap_or(v);
                            if let Some(n) = inner.get::<u32>() {
                                cb(n == 1);
                            }
                        }
                    },
                );
                glib::MainLoop::new(Some(&ctx), false).run();
            })
            .ok();
        })
        .ok();
}

/// Open a verified .deb in GNOME Software (which shows details and asks for
/// authentication); fall back to pkexec apt-get.
pub fn open_installer(deb: &Path) -> Result<&'static str, String> {
    if which::which("gnome-software").is_ok()
        && spawn_detached("gnome-software", &[OsStr::new("--local-filename"), deb.as_os_str()])
    {
        return Ok("Software");
    }
    if which::which("pkexec").is_ok() && which::which("apt-get").is_ok() {
        let status = std::process::Command::new("pkexec")
            .args([OsStr::new("apt-get"), OsStr::new("install"), OsStr::new("-y"), deb.as_os_str()])
            .status()
            .map_err(|e| e.to_string())?;
        return if status.success() { Ok("apt") } else { Err("Installation was cancelled or failed.".into()) };
    }
    Err("No graphical package installer found. Install the downloaded package with: sudo apt install ./<file>.deb".into())
}
