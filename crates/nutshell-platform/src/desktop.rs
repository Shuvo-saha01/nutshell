//! Small desktop services: notifications, opening/revealing files, links,
//! the system colour scheme and handing packages to the system installer.

use std::path::{Path, PathBuf};

/// Desktop-entry id and icon name (see integrations/linux/nutshell.desktop).
const APP_ID: &str = "io.github.raunaksahahere.Nutshell";

/// Desktop notification. With `target`, clicking it (or its "Open" /
/// "Show in Folder" actions, where supported) opens/reveals that path.
/// On Windows the actions are toast buttons.
pub fn notify(summary: &str, body: &str, target: Option<&Path>, is_error: bool) {
    let mut n = notify_rust::Notification::new();
    // Icon and desktop-entry id match the installed
    // io.github.raunaksahahere.Nutshell.desktop and hicolor icons.
    n.appname("Nutshell").summary(summary).body(body).icon(APP_ID);
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        n.urgency(if is_error { notify_rust::Urgency::Critical } else { notify_rust::Urgency::Normal });
        n.hint(notify_rust::Hint::DesktopEntry(APP_ID.into()));
        if target.is_some() {
            n.action("default", "Open").action("open", "Open").action("folder", "Show in Folder");
        }
    }
    #[cfg(windows)]
    {
        if let Some(id) = crate::windows::toast_app_id() {
            n.app_id(id);
        }
        if target.is_some() {
            n.action("open", "Open").action("folder", "Show in folder");
        }
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    let _ = is_error;
    let target: Option<PathBuf> = target.map(Path::to_path_buf);
    // Waiting for an action blocks, so do it off the caller's thread.
    std::thread::spawn(move || match n.show() {
        Ok(_handle) => {
            #[cfg(any(all(unix, not(target_os = "macos")), windows))]
            if let Some(t) = target {
                _handle.wait_for_action(|action| match action {
                    "folder" => reveal(&t),
                    "default" | "open" => open(&t),
                    _ => {}
                });
            }
            #[cfg(not(any(all(unix, not(target_os = "macos")), windows)))]
            let _ = target;
        }
        Err(e) => log::warn!("notification failed: {e}"),
    });
}

/// Open a file or folder with its default application.
pub fn open(path: &Path) {
    #[cfg(target_os = "linux")]
    crate::linux::desktop::open(path);
    #[cfg(windows)]
    crate::windows::open(path);
    #[cfg(target_os = "macos")]
    crate::macos::open(path);
    #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
    let _ = path;
}

/// Show the containing folder with the file selected.
pub fn reveal(path: &Path) {
    #[cfg(target_os = "linux")]
    crate::linux::desktop::reveal(path);
    #[cfg(windows)]
    crate::windows::reveal(path);
    #[cfg(target_os = "macos")]
    crate::macos::reveal(path);
    #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
    let _ = path;
}

/// Open an http(s) link in the browser. Other schemes are refused.
pub fn open_url(url: &str) -> bool {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return false;
    }
    #[cfg(target_os = "linux")]
    crate::linux::desktop::open_uri(url);
    #[cfg(windows)]
    crate::windows::open_uri(url);
    #[cfg(target_os = "macos")]
    crate::macos::open_uri(url);
    true
}

/// True when the desktop prefers a dark colour scheme.
pub fn prefers_dark() -> bool {
    #[cfg(target_os = "linux")]
    if let Some(dark) = crate::linux::desktop::portal_prefers_dark() {
        return dark;
    }
    matches!(dark_light::detect(), Ok(dark_light::Mode::Dark))
}

/// Hand a verified installer package to the system installer. Returns a
/// short description of what was launched.
pub fn open_installer(package: &Path) -> Result<&'static str, String> {
    #[cfg(target_os = "linux")]
    return crate::linux::desktop::open_installer(package);
    #[cfg(windows)]
    return crate::windows::open_installer(package);
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = package;
        Err("Not supported on this platform.".into())
    }
}
