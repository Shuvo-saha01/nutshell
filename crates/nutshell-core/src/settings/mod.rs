//! Persistent user settings (~/.config/nutshell/settings.json;
//! %APPDATA%\Nutshell\settings.json on Windows).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::conversion::output::Collision;

pub const DEFAULT_SHORTCUT: &str = "Super+Shift+C";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    // General
    pub launch_on_startup: bool,
    pub theme: Theme,
    /// None = save next to the original file.
    pub output_dir: Option<PathBuf>,
    pub remember_last_format: bool,
    pub notifications: bool,
    pub keep_running: bool,
    // Shortcut
    pub shortcut: String,
    // Conversion defaults
    pub image_quality: u8,
    pub pdf_page_size: String,
    pub raster_dpi: u32,
    pub collision: Collision,
    pub ask_before_overwrite: bool,
    // History
    pub history_enabled: bool,
    pub history_limit: u32,
    // Updates
    pub check_updates: bool,
    // Remembered state
    pub last_format: HashMap<String, String>,
    pub recent_formats: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            launch_on_startup: false,
            theme: Theme::System,
            output_dir: None,
            remember_last_format: true,
            notifications: true,
            keep_running: true,
            shortcut: DEFAULT_SHORTCUT.into(),
            image_quality: 90,
            pdf_page_size: "a4".into(),
            raster_dpi: 150,
            collision: Collision::KeepBoth,
            ask_before_overwrite: true,
            history_enabled: true,
            history_limit: 500,
            check_updates: true,
            last_format: HashMap::new(),
            recent_formats: Vec::new(),
        }
    }
}

impl Settings {
    /// Clamp values that may have been hand-edited into nonsense.
    pub fn sanitize(mut self) -> Self {
        self.image_quality = self.image_quality.clamp(1, 100);
        self.raster_dpi = self.raster_dpi.clamp(36, 1200);
        self.history_limit = self.history_limit.clamp(10, 100_000);
        if !matches!(self.pdf_page_size.as_str(), "a4" | "letter" | "legal" | "fit") {
            self.pdf_page_size = "a4".into();
        }
        if self.shortcut.trim().is_empty() {
            self.shortcut = DEFAULT_SHORTCUT.into();
        }
        if let Some(d) = &self.output_dir {
            if !d.is_absolute() {
                self.output_dir = None;
            }
        }
        self.recent_formats.truncate(8);
        self
    }

    pub fn record_format(&mut self, from: &str, to: &str) {
        self.last_format.insert(from.to_string(), to.to_string());
        self.recent_formats.retain(|f| f != to);
        self.recent_formats.insert(0, to.to_string());
        self.recent_formats.truncate(8);
    }
}

pub fn config_dir() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join(crate::branding::DATA_DIR_NAME)
}

pub fn default_path() -> PathBuf {
    config_dir().join("settings.json")
}

pub fn load_from(path: &Path) -> Settings {
    match std::fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str::<Settings>(&text) {
            Ok(s) => s.sanitize(),
            Err(e) => {
                log::warn!("settings file unreadable ({e}); keeping a backup and using defaults");
                let _ = std::fs::rename(path, path.with_extension("json.bak"));
                Settings::default()
            }
        },
        Err(_) => Settings::default(),
    }
}

/// Atomic write: temp file + rename, so a crash never leaves half a file.
pub fn save_to(path: &Path, s: &Settings) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(s)?)?;
    std::fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_persistence() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("nested/settings.json");
        let mut s = Settings { shortcut: "Ctrl+Alt+K".into(), theme: Theme::Dark, ..Default::default() };
        s.record_format("pdf", "png");
        save_to(&p, &s).unwrap();
        assert_eq!(load_from(&p), s);
    }

    #[test]
    fn missing_file_gives_defaults() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(load_from(&d.path().join("nope.json")), Settings::default());
    }

    #[test]
    fn corrupt_file_is_backed_up() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        std::fs::write(&p, "{ not json").unwrap();
        assert_eq!(load_from(&p), Settings::default());
        assert!(d.path().join("settings.json.bak").exists());
    }

    #[test]
    fn partial_file_fills_defaults_and_clamps() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        std::fs::write(&p, r#"{"imageQuality": 250, "pdfPageSize": "tabloid", "shortcut": ""}"#).unwrap();
        let s = load_from(&p);
        assert_eq!(s.image_quality, 100);
        assert_eq!(s.pdf_page_size, "a4");
        assert_eq!(s.shortcut, DEFAULT_SHORTCUT);
        assert!(s.history_enabled);
    }

    #[test]
    fn recent_formats_are_mru_and_bounded() {
        let mut s = Settings::default();
        for f in ["a", "b", "c", "a", "d", "e", "f", "g", "h", "i"] {
            s.record_format("x", f);
        }
        assert_eq!(s.recent_formats, ["i", "h", "g", "f", "e", "d", "a", "c"]);
        assert_eq!(s.last_format["x"], "i");
    }
}
