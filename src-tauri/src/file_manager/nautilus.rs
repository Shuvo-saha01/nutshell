//! Nautilus (GNOME Files) bridge — reads the state published by the
//! nautilus-python extension in integrations/linux/nautilus/nutshell.py.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{Selection, SelectionProvider};

pub const EXTENSION_SOURCE: &str = include_str!("../../../integrations/linux/nautilus/nutshell.py");
pub const SYSTEM_EXTENSION: &str = "/usr/share/nautilus-python/extensions/nutshell.py";

#[derive(Debug, Deserialize)]
struct State {
    pid: i32,
    active: bool,
    updated: f64,
    folder: Option<PathBuf>,
    files: Vec<PathBuf>,
}

pub struct Nautilus {
    pub state_file: PathBuf,
}

impl Default for Nautilus {
    fn default() -> Self {
        Nautilus { state_file: state_dir().join("nautilus-selection.json") }
    }
}

pub fn state_dir() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("nutshell")
}

fn process_is_nautilus(pid: i32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/comm"))
        .map(|c| c.trim() == "nautilus" || c.trim().starts_with("org.gnome.Naut"))
        .unwrap_or(false)
}

fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

impl Nautilus {
    pub fn read(&self, check_pid: bool) -> Option<Selection> {
        let text = std::fs::read_to_string(&self.state_file).ok()?;
        let s: State = serde_json::from_str(&text).ok()?;
        if check_pid && !process_is_nautilus(s.pid) {
            return None; // Files has quit; the state is stale
        }
        let files: Vec<PathBuf> = s.files.into_iter().filter(|p| p.is_absolute() && p.is_file()).collect();
        let folder = s.folder.filter(|f| f.is_dir());
        Some(Selection { source: "Files", files, folder, focused: s.active, age_secs: (now() - s.updated).max(0.0) })
    }
}

impl SelectionProvider for Nautilus {
    fn name(&self) -> &'static str {
        "Files (Nautilus)"
    }
    fn selection(&self) -> Option<Selection> {
        self.read(true)
    }
}

// ---- Installation status --------------------------------------------------

pub fn user_extension_path() -> PathBuf {
    dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("nautilus-python/extensions/nutshell.py")
}

fn python_bindings_installed() -> bool {
    let dirs = ["/usr/lib/x86_64-linux-gnu", "/usr/lib/aarch64-linux-gnu", "/usr/lib64", "/usr/lib"];
    dirs.iter().any(|d| Path::new(d).join("nautilus/extensions-4/libnautilus-python.so").exists())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegrationStatus {
    pub nautilus_installed: bool,
    pub python_bindings: bool,
    /// "system" (from the .deb), "user", or null.
    pub extension: Option<&'static str>,
    /// The extension has reported in from a running Nautilus.
    pub active: bool,
    pub running: bool,
}

pub fn status() -> IntegrationStatus {
    let extension = if Path::new(SYSTEM_EXTENSION).exists() {
        Some("system")
    } else if user_extension_path().exists() {
        Some("user")
    } else {
        None
    };
    let running = nautilus_running();
    let active = Nautilus::default().read(true).is_some();
    IntegrationStatus {
        nautilus_installed: which::which("nautilus").is_ok(),
        python_bindings: python_bindings_installed(),
        extension,
        active,
        running,
    }
}

fn nautilus_running() -> bool {
    std::fs::read_dir("/proc")
        .map(|d| {
            d.flatten().any(|e| {
                e.file_name().to_str().map(|s| s.bytes().all(|b| b.is_ascii_digit())).unwrap_or(false)
                    && std::fs::read_to_string(e.path().join("comm")).map(|c| c.trim() == "nautilus").unwrap_or(false)
            })
        })
        .unwrap_or(false)
}

/// Install the extension for this user (used when Nutshell wasn't installed
/// from the .deb, e.g. during development). The .deb ships it system-wide.
pub fn install_user_extension() -> std::io::Result<PathBuf> {
    let p = user_extension_path();
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::write(&p, EXTENSION_SOURCE)?;
    Ok(p)
}

/// Remember where the Nutshell executable is, for the extension's
/// context-menu action.
pub fn write_launcher_hint(exe: &Path) -> std::io::Result<()> {
    let dir = crate::settings::config_dir();
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("launcher"), exe.to_string_lossy().as_bytes())
}

/// Ask Nautilus to quit so it reloads extensions on next launch.
pub fn restart() -> std::io::Result<()> {
    std::process::Command::new("nautilus").arg("-q").status()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_state(dir: &Path, json: serde_json::Value) -> Nautilus {
        let p = dir.join("state.json");
        std::fs::write(&p, json.to_string()).unwrap();
        Nautilus { state_file: p }
    }

    #[test]
    fn reads_selection_and_drops_missing_files() {
        let d = tempfile::tempdir().unwrap();
        let real = d.path().join("a.pdf");
        std::fs::write(&real, "x").unwrap();
        let n = write_state(
            d.path(),
            serde_json::json!({"version":1,"pid":1,"active":true,"updated":now(),"folder":d.path(),
                "files":[real, d.path().join("gone.pdf"), "relative.txt", d.path()]}),
        );
        let s = n.read(false).unwrap();
        assert_eq!(s.files, vec![real]);
        assert!(s.focused);
        assert_eq!(s.folder.as_deref(), Some(d.path()));
        assert!(s.age_secs < 5.0);
    }

    #[test]
    fn stale_pid_is_ignored() {
        let d = tempfile::tempdir().unwrap();
        let n = write_state(d.path(), serde_json::json!({"version":1,"pid":999999,"active":true,"updated":0.0,"folder":null,"files":[]}));
        assert!(n.read(true).is_none());
    }

    #[test]
    fn garbage_state_is_ignored() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("state.json");
        std::fs::write(&p, "{{{").unwrap();
        assert!(Nautilus { state_file: p }.read(false).is_none());
    }

    #[test]
    fn extension_is_bundled() {
        assert!(EXTENSION_SOURCE.contains("class NutshellExtension"));
    }
}
