//! Product identity in one place. To rebrand, change these constants plus
//! `productName`/`identifier` in tauri.conf.json and the package name in
//! the packaging scripts.

pub const PRODUCT_NAME: &str = "Nutshell";
/// Reverse-DNS id: D-Bus name, desktop file id.
pub const APP_ID: &str = "io.github.raunaksahahere.Nutshell";
pub const DBUS_PATH: &str = "/io/github/raunaksahahere/Nutshell";
pub const BINARY: &str = "nutshell";
pub const DEB_PACKAGE: &str = "nutshell";

/// Name of our folder inside the per-user config/data/cache directories:
/// `~/.config/nutshell`, … on Linux; `%APPDATA%\Nutshell` and
/// `%LOCALAPPDATA%\Nutshell` on Windows, where folders are conventionally
/// capitalised. The Windows installer's "remove settings and history"
/// option deletes exactly these folders.
#[cfg(windows)]
pub const DATA_DIR_NAME: &str = "Nutshell";
#[cfg(not(windows))]
pub const DATA_DIR_NAME: &str = "nutshell";

/// Uninstall registry key the Windows installer writes (under HKCU, or HKLM
/// for a machine-wide install), relative to the hive root.
pub const WINDOWS_UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Nutshell";

pub const WEBSITE: &str = "https://github.com/raunaksahahere/nutshell";
pub const REPOSITORY: &str = "https://github.com/raunaksahahere/nutshell";
/// The author's site, linked from Settings → About.
pub const AUTHOR_URL: &str = "https://raunaksahahere.github.io";
pub const RELEASES_PAGE: &str = "https://github.com/raunaksahahere/nutshell/releases";

/// Release manifest checked for updates. Overridable at runtime with
/// NUTSHELL_UPDATE_URL (used by tests and for staging channels).
pub const UPDATE_MANIFEST_URL: &str = "https://github.com/raunaksahahere/nutshell/releases/latest/download/latest.json";

/// minisign public key that release artifacts must be signed with.
/// Generated with `tools/release-sign keygen`; the secret key never enters
/// the repository.
pub const UPDATE_PUBLIC_KEY: &str = include_str!("../../../keys/nutshell-release.pub");

pub fn update_url() -> String {
    std::env::var("NUTSHELL_UPDATE_URL").unwrap_or_else(|_| UPDATE_MANIFEST_URL.to_string())
}
