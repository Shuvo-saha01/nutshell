//! "The files currently selected in the file manager".
//!
//! There is no OS-wide API for this, so each file manager needs a bridge:
//! Nautilus via our nautilus-python extension (Linux), Explorer via the
//! Shell automation COM API (Windows). Adding Dolphin, Nemo, etc. means
//! adding a provider.

use std::path::PathBuf;

use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Selection {
    /// Human name of the file manager that reported it.
    pub source: &'static str,
    pub files: Vec<PathBuf>,
    /// Folder the user is browsing (file picker starting point).
    pub folder: Option<PathBuf>,
    /// True if the file manager window had focus when the shortcut fired.
    pub focused: bool,
    /// Seconds since the selection changed.
    pub age_secs: f64,
    /// On-screen rectangle (physical pixels) of the selected item's icon,
    /// when the file manager exposes it reliably. Only reported for a
    /// single selected file; the popup centres its menu on it.
    pub anchor: Option<crate::placement::Rect>,
}

pub trait SelectionProvider {
    fn name(&self) -> &'static str;
    fn selection(&self) -> Option<Selection>;
}

pub fn providers() -> Vec<Box<dyn SelectionProvider>> {
    #[cfg(target_os = "linux")]
    return vec![Box::new(crate::linux::nautilus::Nautilus::default())];
    #[cfg(windows)]
    return vec![Box::new(crate::windows::Explorer)];
    #[cfg(not(any(target_os = "linux", windows)))]
    vec![]
}

/// The best current selection: a focused file manager wins; otherwise the
/// most recent one (offered as a suggestion, not used automatically).
pub fn current_selection() -> Option<Selection> {
    let mut all: Vec<Selection> = providers().iter().filter_map(|p| p.selection()).collect();
    all.sort_by(|a, b| b.focused.cmp(&a.focused).then(a.age_secs.total_cmp(&b.age_secs)));
    all.into_iter().next()
}

/// Status of the file-manager integration, for the settings UI.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegrationStatus {
    /// "Files (Nautilus)", "File Explorer", ...
    pub file_manager: &'static str,
    pub file_manager_installed: bool,
    /// Runtime prerequisites are present (e.g. python3-nautilus).
    pub prerequisites: bool,
    /// Where the integration is installed: "system", "user", or None.
    pub installed: Option<&'static str>,
    /// The integration has reported in from a running file manager.
    pub active: bool,
    pub running: bool,
    /// Packages to install for missing prerequisites, if any.
    pub prerequisite_hint: Option<String>,
}

pub fn integration_status() -> IntegrationStatus {
    #[cfg(target_os = "linux")]
    return crate::linux::nautilus::status();
    #[cfg(windows)]
    return crate::windows::integration_status();
    #[cfg(not(any(target_os = "linux", windows)))]
    IntegrationStatus {
        file_manager: "",
        file_manager_installed: false,
        prerequisites: false,
        installed: None,
        active: false,
        running: false,
        prerequisite_hint: None,
    }
}

/// Install the per-user integration (Linux: nautilus extension; Windows:
/// Explorer context-menu entry). Returns where it was installed.
pub fn install_integration() -> Result<String, String> {
    #[cfg(target_os = "linux")]
    return crate::linux::nautilus::install_user_extension().map(|p| p.display().to_string()).map_err(|e| e.to_string());
    #[cfg(windows)]
    return crate::windows::install_integration();
    #[cfg(not(any(target_os = "linux", windows)))]
    Err("Not supported on this platform.".into())
}

/// Restart the file manager so it loads the integration.
pub fn restart_file_manager() -> Result<(), String> {
    #[cfg(target_os = "linux")]
    return crate::linux::nautilus::restart().map_err(|e| e.to_string());
    #[cfg(not(target_os = "linux"))]
    Ok(())
}
