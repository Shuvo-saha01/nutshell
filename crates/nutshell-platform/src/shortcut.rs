//! Global shortcut management with per-environment backends.
//!
//! | Environment                 | Backend                                          |
//! |-----------------------------|--------------------------------------------------|
//! | GNOME (Wayland or X11)      | `Desktop`: settings-daemon custom keybinding that runs `nutshell --invoke` |
//! | Other desktops on X11       | `InProcess`: key grab owned by the running app (global-hotkey crate) |
//! | Windows                     | `InProcess`: RegisterHotKey (global-hotkey crate)  |
//! | Other Wayland desktops      | `Manual`: user binds `nutshell --invoke` themselves |
//!
//! `InProcess` registration lives in the app (it needs the event loop); this
//! module decides the backend and implements the `Desktop` one.

use serde::Serialize;

pub use crate::accel::{common_app_conflict, Accel, AccelError};
use crate::env::Environment;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Backend {
    Desktop,
    InProcess,
    Manual,
}

pub fn backend_for(env: &Environment) -> Backend {
    #[cfg(target_os = "linux")]
    {
        if env.is_gnome && crate::linux::gnome::available() {
            return Backend::Desktop;
        }
        if env.session == "x11" {
            return Backend::InProcess;
        }
        Backend::Manual
    }
    #[cfg(windows)]
    {
        let _ = env;
        Backend::InProcess
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = env;
        Backend::Manual
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ConflictInfo {
    pub source: String,
    pub action: String,
    /// "system": the desktop already uses it (ours won't fire).
    /// "app": overrides a common application shortcut everywhere.
    pub kind: &'static str,
}

pub fn conflicts(accel: &Accel, backend: Backend) -> Vec<ConflictInfo> {
    let mut out: Vec<ConflictInfo> = vec![];
    #[cfg(target_os = "linux")]
    if backend == Backend::Desktop {
        out.extend(
            crate::linux::gnome::conflicts(accel)
                .into_iter()
                .map(|c| ConflictInfo { source: c.source, action: c.action, kind: "system" }),
        );
    }
    #[cfg(windows)]
    out.extend(crate::windows::shortcut_conflicts(accel));
    let _ = backend;
    if let Some(what) = common_app_conflict(accel) {
        out.push(ConflictInfo { source: "Applications".into(), action: what.into(), kind: "app" });
    }
    out
}

/// Register with the desktop (Backend::Desktop only). `command` is what the
/// desktop runs, normally `launcher_command("--invoke")`.
pub fn register_desktop(accel: &Accel, command: &str) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    return crate::linux::gnome::register(accel, command);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (accel, command);
        Err("Desktop keybindings aren't used on this platform.".into())
    }
}

pub fn unregister_desktop() -> Result<(), String> {
    #[cfg(target_os = "linux")]
    return crate::linux::gnome::unregister();
    #[cfg(not(target_os = "linux"))]
    Ok(())
}

/// What the desktop currently has registered for Nutshell: (binding in the
/// desktop's own syntax parsed as Accel, command).
pub fn desktop_binding() -> Option<(Option<Accel>, String)> {
    #[cfg(target_os = "linux")]
    return crate::linux::gnome::current().map(|r| (Accel::parse_gtk(&r.binding), r.command));
    #[cfg(not(target_os = "linux"))]
    None
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub backend: Backend,
    pub shortcut: String,
    pub registered: bool,
    /// Command a user can bind manually.
    pub command: String,
    pub message: Option<String>,
    pub desktop: String,
    pub session: String,
}
