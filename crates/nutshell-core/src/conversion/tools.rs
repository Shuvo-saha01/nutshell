//! Discovery of external conversion tools.
//!
//! On Linux tools are found on PATH. On Windows the usual installers don't
//! always put them there (the LibreOffice MSI never does; winget only adds
//! its "Links" folder to PATH for processes started after the install), so
//! [`locate`] also looks in the well-known install locations.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::RwLock;

use once_cell::sync::Lazy;
use serde::Serialize;

use super::registry::{Tool, ROUTES};

static CACHE: Lazy<RwLock<Option<HashMap<Tool, bool>>>> = Lazy::new(|| RwLock::new(None));

fn probe(tool: Tool) -> bool {
    installed_set(tool).is_some()
}

/// The first set of the tool's executables that is completely installed.
pub fn installed_set(tool: Tool) -> Option<&'static [&'static str]> {
    tool.alternatives().iter().copied().find(|set| set.iter().all(|b| locate(b).is_some()))
}

/// Full path of an external program, or None if it isn't installed.
pub fn locate(bin: &str) -> Option<PathBuf> {
    which::which(bin).ok().or_else(|| install_locations(bin))
}

#[cfg(not(windows))]
fn install_locations(_bin: &str) -> Option<PathBuf> {
    None
}

/// Where Windows installers put the tools when they aren't on PATH.
#[cfg(windows)]
fn install_locations(bin: &str) -> Option<PathBuf> {
    use std::path::Path;

    // soffice.com is LibreOffice's console launcher: unlike soffice.exe it
    // waits for the conversion and forwards its output.
    let names = [format!("{bin}.com"), format!("{bin}.exe")];
    let find_in = |dir: &Path| names.iter().map(|n| dir.join(n)).find(|p| p.is_file());
    let env_dir = |k: &str| std::env::var_os(k).map(PathBuf::from);

    let mut dirs: Vec<PathBuf> = vec![];
    for pf in ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"].into_iter().filter_map(env_dir) {
        dirs.push(pf.join(r"LibreOffice\program"));
        dirs.push(pf.join(r"ffmpeg\bin"));
        dirs.push(pf.join(r"poppler\Library\bin"));
        dirs.push(pf.join(r"poppler\bin"));
        // Versioned folders: ImageMagick-7.1.1-Q16-HDRI, gs\gs10.04.0\bin
        if let Ok(entries) = std::fs::read_dir(&pf) {
            for e in entries.flatten() {
                if e.file_name().to_string_lossy().starts_with("ImageMagick-") {
                    dirs.push(e.path());
                }
            }
        }
        if let Ok(entries) = std::fs::read_dir(pf.join("gs")) {
            for e in entries.flatten() {
                dirs.push(e.path().join("bin"));
            }
        }
    }
    let local = env_dir("LOCALAPPDATA");
    if let Some(l) = &local {
        dirs.push(l.join(r"Microsoft\WinGet\Links"));
        dirs.push(l.join(r"Programs\LibreOffice\program"));
    }
    if let Some(pd) = env_dir("ProgramData") {
        dirs.push(pd.join(r"chocolatey\bin"));
    }
    if let Some(home) = env_dir("USERPROFILE") {
        dirs.push(home.join(r"scoop\shims"));
    }
    if let Some(found) = dirs.iter().find_map(|d| find_in(d)) {
        return Some(found);
    }

    // winget "portable" packages (Poppler) unpack into a versioned folder
    // such as Packages\oschwartz10612.Poppler_<source>\poppler-24.08.0\Library\bin.
    let packages = local?.join(r"Microsoft\WinGet\Packages");
    let ours: Vec<String> = Tool::ALL.iter().map(|t| format!("{}_", t.winget_id())).collect();
    std::fs::read_dir(packages)
        .ok()?
        .flatten()
        .filter(|e| ours.iter().any(|p| e.file_name().to_string_lossy().starts_with(p.as_str())))
        .find_map(|e| find_below(&e.path(), &find_in, 3))
}

/// Breadth-limited search for a program in `dir` and its subfolders.
#[cfg(windows)]
fn find_below(dir: &std::path::Path, find_in: &dyn Fn(&std::path::Path) -> Option<PathBuf>, depth: u32) -> Option<PathBuf> {
    find_in(dir).or_else(|| {
        if depth == 0 {
            return None;
        }
        std::fs::read_dir(dir)
            .ok()?
            .flatten()
            .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
            .find_map(|e| find_below(&e.path(), find_in, depth - 1))
    })
}

/// Debian/Ubuntu packages for HEIC/AVIF. Since libheif 1.16 (Ubuntu
/// 24.04, Debian 13) the codecs are separate plugins, and the HEVC one is in
/// Ubuntu's universe, so nothing pulls it in; older releases have neither
/// the plugins nor the packages.
pub fn heif_apt_packages() -> &'static [&'static str] {
    static SPLIT: Lazy<bool> = Lazy::new(|| {
        std::process::Command::new("apt-cache")
            .args(["show", "--no-all-versions", "libheif-plugin-libde265"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    });
    if cfg!(target_os = "linux") && *SPLIT {
        &["libheif-examples", "libheif-plugin-libde265", "libheif-plugin-dav1d"]
    } else {
        &["libheif-examples"]
    }
}

pub fn refresh() {
    let map = Tool::ALL.iter().map(|&t| (t, probe(t))).collect();
    *CACHE.write().unwrap() = Some(map);
}

pub fn available(tool: Tool) -> bool {
    if CACHE.read().unwrap().is_none() {
        refresh();
    }
    CACHE.read().unwrap().as_ref().and_then(|m| m.get(&tool).copied()).unwrap_or(false)
}

pub fn missing_for(requires: &[Tool]) -> Option<Tool> {
    requires.iter().copied().find(|&t| !available(t))
}

pub fn path_of(bin: &str) -> Option<PathBuf> {
    locate(bin)
}

#[derive(Debug, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PackageManager {
    Apt,
    Dnf,
    Pacman,
    Winget,
    Unknown,
}

/// Windows: winget ships with Windows 10 1809+ / 11 (App Installer), so
/// it's always the suggestion there.
#[cfg(windows)]
pub fn package_manager() -> PackageManager {
    PackageManager::Winget
}

#[cfg(not(windows))]
pub fn package_manager() -> PackageManager {
    if which::which("apt-get").is_ok() {
        PackageManager::Apt
    } else if which::which("dnf").is_ok() {
        PackageManager::Dnf
    } else if which::which("pacman").is_ok() {
        PackageManager::Pacman
    } else {
        PackageManager::Unknown
    }
}

pub fn install_command(tool: Tool, pm: PackageManager) -> Option<String> {
    match pm {
        PackageManager::Apt => Some(format!("sudo apt install {}", tool.apt_packages().join(" "))),
        PackageManager::Dnf => Some(format!("sudo dnf install {}", tool.dnf_packages().join(" "))),
        PackageManager::Pacman => Some(format!("sudo pacman -S {}", tool.pacman_packages().join(" "))),
        PackageManager::Winget => Some(format!("winget install --id {} -e", tool.winget_id())),
        PackageManager::Unknown => None,
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolStatus {
    pub id: Tool,
    pub name: &'static str,
    pub installed: bool,
    pub path: Option<String>,
    pub version: Option<String>,
    pub install_command: Option<String>,
    /// Number of conversion routes that need this tool.
    pub routes: usize,
    /// Example conversions unlocked by this tool.
    pub examples: Vec<String>,
}

fn version_of(tool: Tool) -> Option<String> {
    let set = installed_set(tool)?;
    let (bin, arg) = match tool {
        Tool::LibreOffice => ("soffice", "--version"),
        Tool::Poppler => ("pdftoppm", "-v"),
        Tool::Ffmpeg => ("ffmpeg", "-version"),
        Tool::Heif if matches!(set[0], "magick" | "convert") => (set[0], "-version"),
        Tool::Heif => (set[0], "--version"),
        Tool::Ghostscript => (set[0], "--version"),
    };
    let mut cmd = std::process::Command::new(locate(bin)?);
    cmd.arg(arg);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window flashing up for console programs.
        cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    let out = cmd.output().ok()?;
    let text = if out.stdout.is_empty() { out.stderr } else { out.stdout };
    let line = String::from_utf8_lossy(&text).lines().next()?.trim().to_string();
    let line = match tool {
        // bare version numbers: say what they belong to
        Tool::Ghostscript => format!("Ghostscript {line}"),
        Tool::Heif if !line.to_lowercase().contains("magick") && !line.contains(bin) => format!("{bin} {line}"),
        _ => line,
    };
    Some(line.chars().take(80).collect())
}

pub fn status_all() -> (PackageManager, Vec<ToolStatus>) {
    refresh();
    let pm = package_manager();
    let statuses = Tool::ALL
        .iter()
        .map(|&t| {
            let needing: Vec<_> = ROUTES.iter().filter(|r| r.requires().contains(&t)).collect();
            // One example per source format gives a representative spread.
            let mut examples: Vec<String> = Vec::new();
            let mut seen_from = std::collections::HashSet::new();
            for r in &needing {
                if examples.len() < 6 && seen_from.insert(r.from) {
                    examples.push(match r.op {
                        Some(op) => format!("{} {}", op.label(), r.from.to_uppercase()),
                        None => format!("{} → {}", r.from.to_uppercase(), r.to.to_uppercase()),
                    });
                }
            }
            let installed = available(t);
            ToolStatus {
                id: t,
                name: t.name(),
                installed,
                path: path_of(installed_set(t).unwrap_or(t.binaries())[0]).map(|p| p.display().to_string()),
                version: if installed { version_of(t) } else { None },
                install_command: install_command(t, pm),
                routes: needing.len(),
                examples,
            }
        })
        .collect();
    (pm, statuses)
}
