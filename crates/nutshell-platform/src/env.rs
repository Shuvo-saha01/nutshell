//! Runtime environment detection and how to re-launch ourselves.

use std::path::PathBuf;

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Environment {
    pub os: &'static str,
    /// e.g. "GNOME", "KDE", "zorin:GNOME"; "Windows" on Windows.
    pub desktop: String,
    /// "wayland" | "x11" | "windows" | "unknown"
    pub session: String,
    pub is_gnome: bool,
    pub distro: String,
}

#[cfg(target_os = "linux")]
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
    let is_gnome = desktop
        .split(':')
        .any(|d| matches!(d.to_ascii_uppercase().as_str(), "GNOME" | "GNOME-CLASSIC" | "UNITY"));
    let distro = std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|t| t.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=").map(|v| v.trim_matches('"').to_string())))
        .unwrap_or_else(|| "Linux".into());
    Environment { os: "linux", desktop, session, is_gnome, distro }
}

#[cfg(windows)]
pub fn environment() -> Environment {
    Environment { os: "windows", desktop: "Windows".into(), session: "windows".into(), is_gnome: false, distro: "Windows".into() }
}

#[cfg(target_os = "macos")]
pub fn environment() -> Environment {
    Environment { os: "macos", desktop: "macOS".into(), session: "macos".into(), is_gnome: false, distro: "macOS".into() }
}

#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
pub fn environment() -> Environment {
    Environment { os: std::env::consts::OS, desktop: String::new(), session: "unknown".into(), is_gnome: false, distro: String::new() }
}

/// Path of the running executable as other programs should invoke it.
/// On Linux, prefers /usr/bin/nutshell when that is us (stable across upgrades).
pub fn launcher_path() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_else(|_| "nutshell".into());
    #[cfg(target_os = "linux")]
    let exe = without_deleted_suffix(exe);
    #[cfg(target_os = "linux")]
    {
        let installed = std::path::Path::new("/usr/bin/nutshell");
        if installed.exists() {
            if let (Ok(a), Ok(b)) = (std::fs::canonicalize(&exe), std::fs::canonicalize(installed)) {
                if a == b {
                    return installed.to_path_buf();
                }
            }
        }
    }
    exe
}

/// After a package upgrade replaced the running executable, Linux reports its
/// path as "/usr/bin/nutshell (deleted)". The program to launch is the new
/// file at the original path.
#[cfg(target_os = "linux")]
fn without_deleted_suffix(exe: PathBuf) -> PathBuf {
    match exe.to_str().and_then(|s| s.strip_suffix(" (deleted)")) {
        Some(original) => PathBuf::from(original),
        None => exe,
    }
}

/// Command line for launching Nutshell with extra args, quoted the way
/// desktop files / GNOME keybindings (Linux) or the registry (Windows) expect.
pub fn launcher_command(args: &str) -> String {
    let exe = launcher_path();
    #[cfg(target_os = "linux")]
    let quoted = glib::shell_quote(exe.as_os_str()).to_string_lossy().into_owned();
    #[cfg(not(target_os = "linux"))]
    let quoted = format!("\"{}\"", exe.display());
    format!("{quoted} {args}")
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::path::PathBuf;

    #[test]
    fn launches_the_replaced_executable() {
        assert_eq!(super::without_deleted_suffix(PathBuf::from("/usr/bin/nutshell (deleted)")), PathBuf::from("/usr/bin/nutshell"));
        assert_eq!(super::without_deleted_suffix(PathBuf::from("/opt/my app/nutshell")), PathBuf::from("/opt/my app/nutshell"));
    }
}
