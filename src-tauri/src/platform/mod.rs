//! Platform detection and small OS integrations (autostart, opening files).
//!
//! Everything OS-specific lives under `platform`, `shortcuts` and
//! `file_manager`, so Windows/macOS support can be added by providing new
//! implementations without touching the conversion engine.

pub mod autostart;

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Environment {
    pub os: &'static str,
    /// e.g. "GNOME", "KDE", "zorin:GNOME"
    pub desktop: String,
    /// "wayland" | "x11" | "unknown"
    pub session: String,
    pub is_gnome: bool,
    pub distro: String,
}

pub fn environment() -> Environment {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let session = std::env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| {
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            "wayland".into()
        } else if std::env::var_os("DISPLAY").is_some() {
            "x11".into()
        } else {
            "unknown".into()
        }
    });
    let is_gnome = desktop.split(':').any(|d| matches!(d.to_ascii_uppercase().as_str(), "GNOME" | "GNOME-CLASSIC" | "UNITY"));
    Environment { os: std::env::consts::OS, desktop, session, is_gnome, distro: distro_name() }
}

fn distro_name() -> String {
    std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|t| {
            t.lines()
                .find_map(|l| l.strip_prefix("PRETTY_NAME=").map(|v| v.trim_matches('"').to_string()))
        })
        .unwrap_or_else(|| "Linux".into())
}

/// Path of the running executable as other programs should invoke it.
/// Prefers /usr/bin/nutshell when that is us (stable across upgrades).
pub fn launcher_path() -> std::path::PathBuf {
    let exe = std::env::current_exe().unwrap_or_else(|_| "nutshell".into());
    let installed = std::path::Path::new("/usr/bin/nutshell");
    if installed.exists() {
        if let (Ok(a), Ok(b)) = (std::fs::canonicalize(&exe), std::fs::canonicalize(installed)) {
            if a == b {
                return installed.to_path_buf();
            }
        }
    }
    exe
}

/// Command line for launching Nutshell with extra args, shell-quoted (the
/// way desktop files and GNOME keybindings parse commands).
pub fn launcher_command(args: &str) -> String {
    let exe = launcher_path();
    let quoted = glib::shell_quote(exe.as_os_str());
    format!("{} {args}", quoted.to_string_lossy())
}
