//! Start-on-login via the XDG autostart specification
//! (~/.config/autostart/nutshell.desktop). Per-user; no root needed.

use std::path::{Path, PathBuf};

pub fn entry_path() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("autostart").join("nutshell.desktop")
}

pub fn desktop_entry(command: &str) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=Nutshell\nComment=Keeps the Nutshell conversion shortcut ready\nExec={command}\nIcon=nutshell\nTerminal=false\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\nX-GNOME-Autostart-Delay=2\n"
    )
}

pub fn set_enabled_at(path: &Path, enabled: bool, command: &str) -> std::io::Result<()> {
    if enabled {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(path, desktop_entry(command))
    } else {
        match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

pub fn set_enabled(enabled: bool) -> std::io::Result<()> {
    set_enabled_at(&entry_path(), enabled, &super::launcher_command("--background"))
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
        set_enabled_at(&p, true, "'/opt/my apps/nutshell' --background").unwrap();
        let t = std::fs::read_to_string(&p).unwrap();
        assert!(t.contains("Exec='/opt/my apps/nutshell' --background"));
        set_enabled_at(&p, false, "").unwrap();
        assert!(!p.exists());
        set_enabled_at(&p, false, "").unwrap(); // idempotent
    }
}
