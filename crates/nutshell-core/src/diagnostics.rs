//! Troubleshooting: a small log file, and a report to attach to bug reports.
//!
//! Nutshell usually runs without a terminal (started by the shortcut or at
//! login), so log messages also go to a file in Nutshell's cache folder. It
//! stays small: at start-up a log over 1 MB becomes `nutshell.old.log`
//! (replacing the previous one), and a session stops writing after 4 MB.
//! Like everything else, it never leaves the computer unless the user
//! copies the report somewhere.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::conversion::tools;

const ROTATE_AT: u64 = 1024 * 1024;
const SESSION_CAP: u64 = 4 * 1024 * 1024;

pub fn log_dir() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join(crate::branding::DATA_DIR_NAME)
}

pub fn log_path() -> PathBuf {
    log_dir().join("nutshell.log")
}

/// Writes log lines to stderr and to the log file.
pub struct LogWriter {
    file: Mutex<Option<(File, u64)>>,
}

impl LogWriter {
    /// Open (rotating first if large) the log file. Logging to stderr still
    /// works if the file can't be opened.
    pub fn open() -> LogWriter {
        LogWriter { file: Mutex::new(open_at(&log_path()).ok().map(|f| (f, 0))) }
    }
}

fn open_at(path: &Path) -> io::Result<File> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    if std::fs::metadata(path).map(|m| m.len() > ROTATE_AT).unwrap_or(false) {
        let _ = std::fs::rename(path, path.with_file_name("nutshell.old.log"));
    }
    OpenOptions::new().create(true).append(true).open(path)
}

impl Write for LogWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let _ = io::stderr().write_all(buf);
        if let Ok(mut guard) = self.file.lock() {
            if let Some((f, written)) = guard.as_mut() {
                if *written < SESSION_CAP && f.write_all(buf).is_ok() {
                    *written += buf.len() as u64;
                }
            }
        }
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        if let Ok(mut guard) = self.file.lock() {
            if let Some((f, _)) = guard.as_mut() {
                let _ = f.flush();
            }
        }
        io::stderr().flush()
    }
}

/// The last `n` lines of the log, with the home folder shown as `~`.
pub fn log_tail(n: usize) -> String {
    let text = std::fs::read(log_path()).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(n);
    redact_home(&lines[start..].join("\n"))
}

fn redact_home(s: &str) -> String {
    match dirs::home_dir() {
        Some(h) if h.as_os_str().len() > 1 => s.replace(&*h.to_string_lossy(), "~"),
        _ => s.to_string(),
    }
}

fn os_name() -> String {
    #[cfg(target_os = "linux")]
    {
        let release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
        if let Some(name) = release.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=")) {
            return name.trim_matches('"').to_string();
        }
    }
    std::env::consts::OS.to_string()
}

/// A plain-text report for bug reports: versions, desktop, tools and the
/// end of the log. `extra` adds lines the caller knows (desktop integration).
pub fn report(extra: &[(String, String)]) -> String {
    let mut r = String::new();
    let mut line = |k: &str, v: &str| r.push_str(&format!("{k}: {v}\n"));
    line("Nutshell", crate::updater::CURRENT_VERSION);
    line("System", &format!("{} ({})", os_name(), std::env::consts::ARCH));
    for var in ["XDG_CURRENT_DESKTOP", "XDG_SESSION_TYPE"] {
        if let Ok(v) = std::env::var(var) {
            line(var, &v);
        }
    }
    line("Install", &format!("{:?}", crate::updater::install_method()));
    for (k, v) in extra {
        line(k, v);
    }
    let (_, statuses) = tools::status_all();
    for t in statuses {
        let state = match (t.installed, t.version) {
            (true, Some(v)) => v,
            (true, None) => "installed".into(),
            (false, _) => "not installed".into(),
        };
        line(t.name, &state);
    }
    r.push_str("\nRecent log:\n");
    r.push_str(&log_tail(80));
    r.push('\n');
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_logs_are_rotated() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("nutshell.log");
        std::fs::write(&p, vec![b'x'; ROTATE_AT as usize + 1]).unwrap();
        let mut f = open_at(&p).unwrap();
        f.write_all(b"fresh\n").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"fresh\n");
        assert!(d.path().join("nutshell.old.log").exists());
    }

    #[test]
    fn home_is_hidden() {
        if let Some(h) = dirs::home_dir() {
            let s = format!("opened {}/Documents/a.pdf", h.display());
            assert_eq!(redact_home(&s), "opened ~/Documents/a.pdf");
        }
    }
}
