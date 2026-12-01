//! File-manager integrations: where the "currently selected files" come from.
//!
//! There is no system-wide API for "the file selected in the file manager",
//! so each file manager needs its own bridge. Providers are tried in order;
//! adding Dolphin, Nemo, etc. means adding a provider here.

pub mod nautilus;

use std::path::PathBuf;

use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Selection {
    /// Which file manager reported it.
    pub source: &'static str,
    pub files: Vec<PathBuf>,
    /// Folder the user is browsing (for the file picker's starting point).
    pub folder: Option<PathBuf>,
    /// True if the file manager window had focus when the shortcut fired.
    pub focused: bool,
    /// Seconds since the selection changed.
    pub age_secs: f64,
}

pub trait SelectionProvider {
    fn name(&self) -> &'static str;
    fn selection(&self) -> Option<Selection>;
}

pub fn providers() -> Vec<Box<dyn SelectionProvider>> {
    vec![Box::new(nautilus::Nautilus::default())]
}

/// The best current selection: a focused file manager wins; otherwise the
/// most recent one (offered as a suggestion, not used automatically).
pub fn current_selection() -> Option<Selection> {
    let mut all: Vec<Selection> = providers().iter().filter_map(|p| p.selection()).collect();
    all.sort_by(|a, b| b.focused.cmp(&a.focused).then(a.age_secs.total_cmp(&b.age_secs)));
    all.into_iter().next()
}
