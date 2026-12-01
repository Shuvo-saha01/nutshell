//! Start-on-login via the XDG autostart specification
//! (~/.config/autostart/nutshell.desktop). Per-user; no root needed.

use std::path::{Path, PathBuf};

pub fn entry_path() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("autostart").join("nutshell.desktop")
}

/// `try_exec` makes the session skip the entry if Nutshell is uninstalled.
pub fn desktop_entry(command: &str, try_exec: &str) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=Nutshell\nComment=Keeps the Nutshell conversion shortcut ready\nExec={command}\nTryExec={try_exec}\nIcon=io.github.raunaksahahere.Nutshell\nTerminal=false\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\nX-GNOME-Autostart-Delay=2\n"
    )
}

pub fn set_enabled_at(path: &Path, enabled: bool, command: &str, try_exec: &str) -> std::io::Result<()> {
    if enabled {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(path, desktop_entry(command, try_exec))
    } else {
        match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

pub fn set_enabled(enabled: bool) -> std::io::Result<()> {
    let exe = crate::env::launcher_path();
    set_enabled_at(&entry_path(), enabled, &crate::env::launcher_command("--background"), &exe.to_string_lossy())
}

pub fn is_enabled() -> bool {
    std::fs::read_to_string(entry_path())
        .map(|t| !t.contains("X-GNOME-Autostart-enabled=false") && !t.contains("Hidden=true"))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enable_disable() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("autostart/nutshell.desktop");
        set_enabled_at(&p, true, "'/opt/my apps/nutshell' --background", "/opt/my apps/nutshell").unwrap();
        let t = std::fs::read_to_string(&p).unwrap();
        assert!(t.contains("Exec='/opt/my apps/nutshell' --background"));
        assert!(t.contains("TryExec=/opt/my apps/nutshell"));
        set_enabled_at(&p, false, "", "").unwrap();
        assert!(!p.exists());
        set_enabled_at(&p, false, "", "").unwrap(); // idempotent
    }
}
