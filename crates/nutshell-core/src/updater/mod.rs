//! Update checking and installation.
//!
//! A desktop app must not overwrite files owned by the system package
//! manager. So:
//! * **APT repository installs** — updates arrive through `apt upgrade` /
//!   Software Updater like any other package; we only *notify*.
//! * **Standalone .deb installs** — we download the new .deb, verify its
//!   SHA-256 *and* minisign signature against the key compiled into the app,
//!   then hand it to the system installer (GNOME Software, or
//!   `pkexec apt-get install`, which asks for the user's password).
//! * **Windows installer** — same verification of the new setup .exe, which
//!   is then launched like any installer (the user sees its UI).
//! * **Development builds** — we point to the releases page.
//!
//! The manifest (`latest.json`) is produced by `scripts/release.sh`.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::branding;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Artifact key for this build in the manifest's `platforms` map.
pub fn platform_key() -> String {
    let arch = std::env::consts::ARCH;
    match std::env::consts::OS {
        "linux" => format!("linux-{arch}-deb"),
        "windows" => format!("windows-{arch}-nsis"),
        "macos" => format!("darwin-{arch}-dmg"),
        os => format!("{os}-{arch}"),
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Artifact {
    pub url: String,
    pub sha256: String,
    /// Full minisign signature file contents.
    pub signature: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Manifest {
    pub version: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub pub_date: String,
    #[serde(default)]
    pub platforms: HashMap<String, Artifact>,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum InstallMethod {
    /// Installed from the Nutshell APT repository.
    Apt,
    /// Installed from a downloaded .deb.
    Deb,
    /// Installed by the Windows setup program.
    Installer,
    /// Running from a build directory.
    Dev,
}

/// Installed by our setup program: it registers an uninstall entry whose
/// InstallLocation is the folder this executable runs from.
#[cfg(windows)]
pub fn install_method() -> InstallMethod {
    let Some(exe_dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) else {
        return InstallMethod::Dev;
    };
    let installed_here = [windows_registry::CURRENT_USER, windows_registry::LOCAL_MACHINE].iter().any(|hive| {
        hive.open(branding::WINDOWS_UNINSTALL_KEY)
            .and_then(|k| k.get_string("InstallLocation"))
            .map(|loc| {
                let loc = Path::new(loc.trim_end_matches('\\'));
                // Paths compare case-sensitively; Windows paths aren't.
                loc.as_os_str().eq_ignore_ascii_case(exe_dir.as_os_str())
                    || crate::conversion::output::same_file(loc, &exe_dir)
            })
            .unwrap_or(false)
    });
    if installed_here {
        InstallMethod::Installer
    } else {
        InstallMethod::Dev
    }
}

#[cfg(not(windows))]
pub fn install_method() -> InstallMethod {
    let sources = ["/etc/apt/sources.list.d/nutshell.list", "/etc/apt/sources.list.d/nutshell.sources"];
    let from_deb = std::env::current_exe().map(|e| e.starts_with("/usr")).unwrap_or(false) && deb_installed();
    if from_deb && sources.iter().any(|s| Path::new(s).exists()) {
        InstallMethod::Apt
    } else if from_deb {
        InstallMethod::Deb
    } else {
        InstallMethod::Dev
    }
}

/// Whether the nutshell package is installed, asked through dpkg's public
/// interface (dpkg's database layout is private; lintian flags direct reads).
#[cfg(not(windows))]
fn deb_installed() -> bool {
    std::process::Command::new("dpkg-query")
        .args(["-W", "-f=${db:Status-Status}", branding::DEB_PACKAGE])
        .stderr(std::process::Stdio::null())
        .output()
        .map(|o| o.status.success() && o.stdout == b"installed")
        .unwrap_or(false)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current: String,
    pub latest: String,
    pub available: bool,
    pub notes: String,
    pub pub_date: String,
    pub method: InstallMethod,
    /// Present when this platform has a downloadable artifact.
    pub artifact: Option<Artifact>,
    pub releases_page: String,
}

#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error("Couldn't reach the update server. Check your internet connection.")]
    Network(String),
    /// The server answered, but there is no published release (HTTP 404).
    #[error("No release has been published on the update server yet.")]
    NotPublished,
    #[error("The update server returned an invalid response.")]
    BadManifest(String),
    #[error("The downloaded update is corrupted (checksum mismatch).")]
    Checksum,
    #[error("The downloaded update isn't signed by the Nutshell release key.")]
    Signature(String),
    #[error("No update package is available for this system.")]
    NoArtifact,
    #[error("Couldn't save the update: {0}")]
    Io(String),
    #[error("{0}")]
    Install(String),
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .user_agent(format!("{}/{CURRENT_VERSION}", branding::PRODUCT_NAME))
        .build()
        .into()
}

/// Only HTTPS is accepted, except plain HTTP to the local machine (tests,
/// local staging servers). Signatures are verified either way.
pub fn url_allowed(url: &str) -> bool {
    if url.starts_with("https://") {
        return true;
    }
    let Some(rest) = url.strip_prefix("http://") else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit_once(':').map(|(h, _)| h).unwrap_or(host);
    matches!(host, "127.0.0.1" | "localhost" | "[::1]")
}

fn get(url: &str) -> Result<ureq::http::Response<ureq::Body>, UpdateError> {
    if !url_allowed(url) {
        return Err(UpdateError::Network(format!("refusing insecure URL {url}")));
    }
    agent().get(url).call().map_err(|e| match e {
        ureq::Error::StatusCode(404) => UpdateError::NotPublished,
        ureq::Error::StatusCode(code) => UpdateError::BadManifest(format!("HTTP {code}")),
        e => UpdateError::Network(e.to_string()),
    })
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    match (semver::Version::parse(latest.trim_start_matches('v')), semver::Version::parse(current)) {
        (Ok(l), Ok(c)) => l > c,
        _ => false,
    }
}

pub fn check_url(url: &str) -> Result<UpdateInfo, UpdateError> {
    let mut resp = get(url)?;
    let manifest: Manifest = resp
        .body_mut()
        .with_config()
        .limit(1024 * 1024)
        .read_json()
        .map_err(|e| UpdateError::BadManifest(e.to_string()))?;
    semver::Version::parse(manifest.version.trim_start_matches('v')).map_err(|e| UpdateError::BadManifest(e.to_string()))?;
    let latest = manifest.version.trim_start_matches('v').to_string();
    Ok(UpdateInfo {
        current: CURRENT_VERSION.into(),
        available: is_newer(&latest, CURRENT_VERSION),
        latest,
        notes: manifest.notes.chars().take(20_000).collect(),
        pub_date: manifest.pub_date,
        method: install_method(),
        artifact: manifest.platforms.get(&platform_key()).cloned(),
        releases_page: branding::RELEASES_PAGE.into(),
    })
}

/// Version of the Nutshell executable installed at `exe`, read by running
/// `exe --version`. After an update has replaced the program on disk this is
/// newer than [`CURRENT_VERSION`], which is the version of the running process.
pub fn installed_version(exe: &Path) -> Option<String> {
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("--version").stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = cmd.output().ok()?;
    out.status.success().then(|| parse_version_output(&String::from_utf8_lossy(&out.stdout))).flatten()
}

/// "Nutshell 2.1.0" → "2.1.0"
fn parse_version_output(s: &str) -> Option<String> {
    let v = s.trim().strip_prefix(branding::PRODUCT_NAME)?.trim();
    semver::Version::parse(v).ok().map(|v| v.to_string())
}

/// True when a newer version than the running one is installed at `exe`:
/// the update has finished and only a restart is missing.
pub fn restart_pending(exe: &Path) -> Option<String> {
    installed_version(exe).filter(|v| is_newer(v, CURRENT_VERSION))
}

/// Wait until process `pid` has exited, or `timeout` passes. Returns true if
/// it exited (or never existed). Used when restarting: the new process waits
/// for the old one to release the single-instance socket.
pub fn wait_for_exit(pid: u32, timeout: Duration) -> bool {
    #[cfg(unix)]
    {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            // kill(pid, 0) checks for existence without sending a signal.
            let gone = unsafe { libc::kill(pid as libc::pid_t, 0) } != 0
                && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH);
            if gone {
                return true;
            }
            if std::time::Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
        use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
        let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if h.is_null() {
            return true;
        }
        let r = WaitForSingleObject(h, timeout.as_millis().min(u32::MAX as u128) as u32);
        CloseHandle(h);
        r == WAIT_OBJECT_0
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (pid, timeout);
        true
    }
}

pub fn check() -> Result<UpdateInfo, UpdateError> {
    check_url(&branding::update_url())
}

pub fn verify(data: &[u8], artifact: &Artifact, public_key: &str) -> Result<(), UpdateError> {
    let digest = hex::encode(Sha256::digest(data));
    if !digest.eq_ignore_ascii_case(artifact.sha256.trim()) {
        return Err(UpdateError::Checksum);
    }
    let pk = minisign_verify::PublicKey::from_base64(public_key.trim()).map_err(|e| UpdateError::Signature(e.to_string()))?;
    let sig = minisign_verify::Signature::decode(&artifact.signature).map_err(|e| UpdateError::Signature(e.to_string()))?;
    pk.verify(data, &sig, false).map_err(|e| UpdateError::Signature(e.to_string()))
}

pub fn updates_dir() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join(branding::DATA_DIR_NAME).join("updates")
}

/// Download + verify. Only a verified file is ever written under its final name.
pub fn download(artifact: &Artifact, version: &str, dir: &Path, progress: impl Fn(u64, u64)) -> Result<PathBuf, UpdateError> {
    download_verified(artifact, version, dir, branding::UPDATE_PUBLIC_KEY, progress)
}

pub fn download_verified(
    artifact: &Artifact,
    version: &str,
    dir: &Path,
    public_key: &str,
    progress: impl Fn(u64, u64),
) -> Result<PathBuf, UpdateError> {
    let mut resp = get(&artifact.url)?;
    let total = artifact.size.max(resp.headers().get("content-length").and_then(|v| v.to_str().ok()?.parse().ok()).unwrap_or(0));
    let mut reader = resp.body_mut().with_config().limit(512 * 1024 * 1024).reader();
    let mut data = Vec::with_capacity(total as usize);
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf).map_err(|e| UpdateError::Network(e.to_string()))?;
        if n == 0 {
            break;
        }
        data.extend_from_slice(&buf[..n]);
        progress(data.len() as u64, total);
    }
    verify(&data, artifact, public_key)?;
    std::fs::create_dir_all(dir).map_err(|e| UpdateError::Io(e.to_string()))?;
    let path = dir.join(package_file_name(version));
    let mut tmp = path.clone().into_os_string();
    tmp.push(".part");
    std::fs::write(&tmp, &data).map_err(|e| UpdateError::Io(e.to_string()))?;
    std::fs::rename(&tmp, &path).map_err(|e| UpdateError::Io(e.to_string()))?;
    Ok(path)
}

/// File name a downloaded update is saved under (`version` is sanitised).
pub fn package_file_name(version: &str) -> String {
    let safe_version: String = version.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+')).collect();
    if cfg!(windows) {
        format!("{}-{safe_version}-x64-setup.exe", branding::PRODUCT_NAME)
    } else {
        format!("{}_{safe_version}_{}.deb", branding::DEB_PACKAGE, deb_arch())
    }
}

pub fn deb_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_comparison() {
        assert!(is_newer("1.0.1", "1.0.0"));
        assert!(is_newer("v2.0.0", "1.9.9"));
        assert!(!is_newer("1.0.0", "1.0.0"));
        assert!(!is_newer("0.9.0", "1.0.0"));
        assert!(!is_newer("1.0.0-beta.1", "1.0.0"));
        assert!(!is_newer("garbage", "1.0.0"));
    }

    #[test]
    fn only_https_or_loopback() {
        assert!(url_allowed("https://github.com/x/latest.json"));
        assert!(url_allowed("http://127.0.0.1:8080/latest.json"));
        assert!(url_allowed("http://localhost/x"));
        assert!(!url_allowed("http://example.com/latest.json"));
        assert!(!url_allowed("http://127.0.0.1.evil.com/x"));
        assert!(!url_allowed("http://localhost@evil.com/x"));
        assert!(!url_allowed("file:///etc/passwd"));
        assert!(!url_allowed("ftp://x"));
    }

    #[test]
    fn reads_the_installed_version() {
        assert_eq!(parse_version_output("Nutshell 2.1.0\n").as_deref(), Some("2.1.0"));
        assert_eq!(parse_version_output("Nutshell 2.1.0-rc.1").as_deref(), Some("2.1.0-rc.1"));
        assert_eq!(parse_version_output("Something 2.1.0"), None);
        assert_eq!(parse_version_output("Nutshell garbage"), None);
        // the test binary prints no version
        assert_eq!(installed_version(Path::new("/nonexistent/nutshell")), None);
    }

    #[test]
    fn waits_for_a_process_to_exit() {
        let mut child = std::process::Command::new(if cfg!(windows) { "cmd" } else { "sleep" })
            .args(if cfg!(windows) { vec!["/C", "ping -n 2 127.0.0.1 >NUL"] } else { vec!["0.3"] })
            .spawn()
            .unwrap();
        let pid = child.id();
        assert!(!wait_for_exit(pid, Duration::from_millis(50)) || cfg!(windows));
        let _ = child.wait(); // reap it, so the pid really disappears
        assert!(wait_for_exit(pid, Duration::from_secs(5)));
    }

    #[test]
    fn platform_key_shape() {
        assert!(platform_key().starts_with("linux-") || !cfg!(target_os = "linux"));
        assert!(platform_key().ends_with("-nsis") || !cfg!(windows));
    }

    #[test]
    fn package_file_names() {
        let name = package_file_name("2.0.1/../x");
        if cfg!(windows) {
            assert_eq!(name, "Nutshell-2.0.1..x-x64-setup.exe");
        } else {
            assert!(name.starts_with("nutshell_2.0.1..x_") && name.ends_with(".deb"), "{name}");
        }
    }
}
