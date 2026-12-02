//! Desktop integration for Nutshell.
//!
//! Everything OS-specific lives in this crate behind one API, so the UI and
//! the conversion core are platform-independent:
//!
//! * [`shortcut`] — global shortcut backends and conflict detection
//! * [`selection`] — files selected in the file manager, and its integration
//! * [`autostart`] — start on login
//! * [`desktop`] — notifications, open/reveal, links, theme, installer hand-off
//! * [`placement`] — pointer and monitor work area for placing the popup
//! * [`file_icon`] — the file manager's icon for a file type
//! * [`single_instance`] — forward requests to the running instance
//! * [`env`] — environment detection and self-launch command lines

pub mod accel;
pub mod autostart;
pub mod desktop;
pub mod env;
pub mod file_icon;
pub mod placement;
pub mod selection;
pub mod shortcut;
pub mod single_instance;

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(windows)]
pub mod windows;
#[cfg(target_os = "macos")]
mod macos;

pub use env::{environment, launcher_command, launcher_path, Environment};

/// Per-user configuration directory (shared with nutshell-core's settings,
/// so the folder name matches `nutshell_core::branding::DATA_DIR_NAME`):
/// `~/.config/nutshell`, or `%APPDATA%\Nutshell` on Windows.
pub fn config_dir() -> std::path::PathBuf {
    let name = if cfg!(windows) { "Nutshell" } else { "nutshell" };
    dirs::config_dir().unwrap_or_else(|| std::path::PathBuf::from(".")).join(name)
}
