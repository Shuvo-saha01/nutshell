//! Global shortcut management with per-environment backends.
//!
//! | Environment              | Backend                                    |
//! |--------------------------|--------------------------------------------|
//! | GNOME (Wayland or X11)   | settings-daemon custom keybinding          |
//! | Other desktops on X11    | in-process key grab (global-shortcut plugin)|
//! | Other Wayland desktops   | manual: user binds `nutshell --invoke`     |
//!
//! The X11 grab lives in the app layer (it needs the Tauri plugin); this
//! module decides which backend applies and implements the GNOME one.

pub mod accel;
pub mod gnome;

use serde::Serialize;

pub use accel::{Accel, AccelError};

use crate::platform::Environment;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Backend {
    Gnome,
    X11,
    Manual,
}

pub fn backend_for(env: &Environment) -> Backend {
    if env.is_gnome && gnome::available() {
        Backend::Gnome
    } else if env.session == "x11" {
        Backend::X11
    } else {
        Backend::Manual
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictInfo {
    pub source: String,
    pub action: String,
    /// "system" conflicts make the shortcut not work; "app" ones override
    /// a common application shortcut everywhere.
    pub kind: &'static str,
}

pub fn conflicts(accel: &Accel, backend: Backend) -> Vec<ConflictInfo> {
    let mut out: Vec<ConflictInfo> = vec![];
    if backend == Backend::Gnome {
        out.extend(
            gnome::conflicts(accel)
                .into_iter()
                .map(|c| ConflictInfo { source: c.source, action: c.action, kind: "system" }),
        );
    }
    if let Some(what) = accel::common_app_conflict(accel) {
        out.push(ConflictInfo { source: "Applications".into(), action: what.into(), kind: "app" });
    }
    out
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub backend: Backend,
    pub shortcut: String,
    pub registered: bool,
    /// Command a user can bind manually in other desktops.
    pub command: String,
    pub message: Option<String>,
    pub desktop: String,
    pub session: String,
}
