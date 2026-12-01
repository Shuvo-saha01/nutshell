//! Product identity in one place. To rebrand, change these constants plus
//! `productName`/`identifier` in tauri.conf.json and the package name in
//! the packaging scripts.

pub const PRODUCT_NAME: &str = "Nutshell";
/// Reverse-DNS id: D-Bus name, desktop file id.
pub const APP_ID: &str = "io.github.raunaksahahere.Nutshell";
pub const DBUS_PATH: &str = "/io/github/raunaksahahere/Nutshell";
pub const BINARY: &str = "nutshell";
pub const DEB_PACKAGE: &str = "nutshell";

pub const WEBSITE: &str = "https://github.com/raunaksahahere/nutshell";
pub const REPOSITORY: &str = "https://github.com/raunaksahahere/nutshell";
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
