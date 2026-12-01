//! Discovery of external conversion tools.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::RwLock;

use once_cell::sync::Lazy;
use serde::Serialize;

use super::registry::{Tool, ROUTES};

static CACHE: Lazy<RwLock<Option<HashMap<Tool, bool>>>> = Lazy::new(|| RwLock::new(None));

fn probe(tool: Tool) -> bool {
    tool.binaries().iter().all(|b| which::which(b).is_ok())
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
    which::which(bin).ok()
}

#[derive(Debug, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PackageManager {
    Apt,
    Dnf,
    Pacman,
    Unknown,
}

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
    let (bin, arg) = match tool {
        Tool::LibreOffice => ("soffice", "--version"),
        Tool::Poppler => ("pdftoppm", "-v"),
        Tool::Ffmpeg => ("ffmpeg", "-version"),
    };
    let out = std::process::Command::new(bin).arg(arg).output().ok()?;
    let text = if out.stdout.is_empty() { out.stderr } else { out.stdout };
    let line = String::from_utf8_lossy(&text).lines().next()?.trim().to_string();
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
                    examples.push(format!("{} → {}", r.from.to_uppercase(), r.to.to_uppercase()));
                }
            }
            let installed = available(t);
            ToolStatus {
                id: t,
                name: t.name(),
                installed,
                path: path_of(t.binaries()[0]).map(|p| p.display().to_string()),
                version: if installed { version_of(t) } else { None },
                install_command: install_command(t, pm),
                routes: needing.len(),
                examples,
            }
        })
        .collect();
    (pm, statuses)
}
