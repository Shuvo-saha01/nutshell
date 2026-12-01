//! Per-user registry integration: the Explorer context-menu entry, start at
//! login, and the toast identity. Only HKEY_CURRENT_USER is ever written.
//!
//! The installer (packaging/windows/nutshell.nsi) writes exactly the same
//! keys and values, so whichever of the two set them up, the other sees it.

use std::io;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows_registry::{Key, CURRENT_USER, LOCAL_MACHINE};

use crate::selection::IntegrationStatus;

/// Explorer verb for all file types (`HKCU\Software\Classes\*\shell\Nutshell`).
pub const CONTEXT_MENU_KEY: &str = r"Software\Classes\*\shell\Nutshell";
pub const CONTEXT_MENU_LABEL: &str = "Convert with Nutshell…";
pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Where Task Manager's "Startup apps" records that the user disabled an entry.
pub const STARTUP_APPROVED_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
pub const VALUE_NAME: &str = "Nutshell";
/// AppUserModelID toasts are sent under; same as `nutshell_core::branding::APP_ID`.
pub const APP_ID: &str = "io.github.raunaksahahere.Nutshell";
/// Registering an AUMID here (DisplayName, IconUri) gives an unpackaged
/// app's notifications its own name and icon. The installer creates it.
const AUMID_KEY: &str = r"Software\Classes\AppUserModelId\io.github.raunaksahahere.Nutshell";

fn quoted(exe: &Path) -> String {
    format!("\"{}\"", exe.display())
}

/// Command Explorer runs for the verb. Explorer starts one process per
/// selected file; the single-instance layer gathers them into one request.
pub fn context_menu_command(exe: &Path) -> String {
    format!("{} --files \"%1\"", quoted(exe))
}

pub fn autostart_command(exe: &Path) -> String {
    format!("{} --background", quoted(exe))
}

/// Write the context-menu verb under `root` (HKCU, or a scratch key in tests).
pub fn install_context_menu(root: &Key, exe: &Path) -> io::Result<()> {
    let verb = root.create(CONTEXT_MENU_KEY)?;
    verb.set_string("", CONTEXT_MENU_LABEL)?;
    verb.set_string("Icon", exe.display().to_string())?;
    // Without this Explorer hides the verb when more than 15 files are selected.
    verb.set_string("MultiSelectModel", "Player")?;
    root.create(format!(r"{CONTEXT_MENU_KEY}\command"))?.set_string("", context_menu_command(exe))?;
    Ok(())
}

/// The executable the registered verb runs, if the verb is registered.
pub fn context_menu_target(root: &Key) -> Option<PathBuf> {
    let cmd = root.open(format!(r"{CONTEXT_MENU_KEY}\command")).ok()?.get_string("").ok()?;
    let exe = cmd.strip_prefix('"')?.split('"').next()?;
    Some(PathBuf::from(exe))
}

pub fn install_integration() -> Result<String, String> {
    install_context_menu(CURRENT_USER, &crate::env::launcher_path())
        .map(|()| format!(r"HKEY_CURRENT_USER\{CONTEXT_MENU_KEY}"))
        .map_err(|e| format!("Couldn't add the Explorer menu entry: {e}"))
}

pub fn integration_status() -> IntegrationStatus {
    let (installed, target) = match context_menu_target(CURRENT_USER) {
        Some(t) => (Some("user"), Some(t)),
        // A machine-wide install may have registered it; we only read HKLM.
        None => match context_menu_target(LOCAL_MACHINE) {
            Some(t) => (Some("system"), Some(t)),
            None => (None, None),
        },
    };
    IntegrationStatus {
        file_manager: "File Explorer",
        file_manager_installed: true,
        prerequisites: true,
        installed,
        // Explorer doesn't report back; the entry works if what it runs exists.
        active: target.is_some_and(|t| t.is_file()),
        running: super::shell::explorer_running(),
        prerequisite_hint: None,
    }
}

// ---- Start at login --------------------------------------------------------

pub fn set_autostart_at(root: &Key, enabled: bool, exe: &Path) -> io::Result<()> {
    if enabled {
        root.create(RUN_KEY)?.set_string(VALUE_NAME, autostart_command(exe))?;
    } else if let Ok(run) = root.options().read().write().open(RUN_KEY) {
        ignore_missing(run.remove_value(VALUE_NAME))?;
    }
    // Forget a "disabled" mark from Task Manager, so that turning it on in
    // Nutshell really turns it on (and off leaves nothing behind).
    if let Ok(approved) = root.options().read().write().open(STARTUP_APPROVED_KEY) {
        ignore_missing(approved.remove_value(VALUE_NAME))?;
    }
    Ok(())
}

pub fn autostart_enabled_at(root: &Key) -> bool {
    let registered = root.open(RUN_KEY).and_then(|k| k.get_string(VALUE_NAME)).is_ok();
    // First byte odd (03) = disabled in Task Manager; even (02) = enabled.
    let disabled = root
        .open(STARTUP_APPROVED_KEY)
        .and_then(|k| k.get_value(VALUE_NAME))
        .map(|v| v.first().is_some_and(|b| b & 1 == 1))
        .unwrap_or(false);
    registered && !disabled
}

fn ignore_missing(r: windows_registry::Result<()>) -> io::Result<()> {
    match r {
        Err(e) if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() => Ok(()),
        other => Ok(other?),
    }
}

pub fn set_autostart(enabled: bool) -> io::Result<()> {
    set_autostart_at(CURRENT_USER, enabled, &crate::env::launcher_path())
}

pub fn autostart_enabled() -> bool {
    autostart_enabled_at(CURRENT_USER)
}

/// The AUMID to send toasts under, once the installer has registered it.
/// Unregistered, Windows may drop the toast, so we then use the default.
pub fn toast_app_id() -> Option<&'static str> {
    CURRENT_USER.open(AUMID_KEY).is_ok().then_some(APP_ID)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A throwaway key standing in for HKEY_CURRENT_USER.
    struct Scratch(String);

    impl Scratch {
        fn new(name: &str) -> (Scratch, Key) {
            let path = format!(r"Software\NutshellTest-{name}-{}", std::process::id());
            let key = CURRENT_USER.create(&path).unwrap();
            (Scratch(path), key)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = CURRENT_USER.remove_tree(&self.0);
        }
    }

    #[test]
    fn commands_are_quoted() {
        let exe = Path::new(r"C:\Users\Jo Smith\AppData\Local\Programs\Nutshell\nutshell.exe");
        assert_eq!(
            context_menu_command(exe),
            r#""C:\Users\Jo Smith\AppData\Local\Programs\Nutshell\nutshell.exe" --files "%1""#
        );
        assert_eq!(
            autostart_command(exe),
            r#""C:\Users\Jo Smith\AppData\Local\Programs\Nutshell\nutshell.exe" --background"#
        );
    }

    #[test]
    fn context_menu_roundtrip() {
        let (_guard, root) = Scratch::new("menu");
        let exe = Path::new(r"C:\Program Files\Nut shell\nutshell.exe");
        assert_eq!(context_menu_target(&root), None);
        install_context_menu(&root, exe).unwrap();
        install_context_menu(&root, exe).unwrap(); // idempotent
        assert_eq!(context_menu_target(&root).as_deref(), Some(exe));
        let verb = root.open(CONTEXT_MENU_KEY).unwrap();
        assert_eq!(verb.get_string("").unwrap(), CONTEXT_MENU_LABEL);
        assert_eq!(verb.get_string("Icon").unwrap(), exe.display().to_string());
        assert_eq!(verb.get_string("MultiSelectModel").unwrap(), "Player");
    }

    #[test]
    fn autostart_roundtrip_and_task_manager_override() {
        let (_guard, root) = Scratch::new("run");
        let exe = Path::new(r"C:\Apps\nutshell.exe");
        assert!(!autostart_enabled_at(&root));
        set_autostart_at(&root, false, exe).unwrap(); // nothing to remove: fine
        set_autostart_at(&root, true, exe).unwrap();
        assert!(autostart_enabled_at(&root));
        assert_eq!(root.open(RUN_KEY).unwrap().get_string(VALUE_NAME).unwrap(), autostart_command(exe));

        // The user disables it in Task Manager…
        let approved = root.create(STARTUP_APPROVED_KEY).unwrap();
        approved.set_bytes(VALUE_NAME, windows_registry::Type::Bytes, &[3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]).unwrap();
        assert!(!autostart_enabled_at(&root));
        // …then turns it on again in Nutshell.
        set_autostart_at(&root, true, exe).unwrap();
        assert!(autostart_enabled_at(&root));

        set_autostart_at(&root, false, exe).unwrap();
        assert!(!autostart_enabled_at(&root));
        assert!(root.open(RUN_KEY).unwrap().get_string(VALUE_NAME).is_err());
    }
}
