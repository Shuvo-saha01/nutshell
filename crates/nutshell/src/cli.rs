//! Command-line interface.

use std::path::{Path, PathBuf};

pub const HELP: &str = "Nutshell — convert the files selected in your file manager.

Usage:
  nutshell                     Open Nutshell (settings window on first launch)
  nutshell --invoke            Convert the files selected in the file manager
                               (this is what the global shortcut runs)
  nutshell [--files] FILE...   Convert the given files
  nutshell --settings [--tab=TAB]
                               Open settings (general, shortcut, conversion,
                               dependencies, history, about)
  nutshell --background        Start in the background (used at login)
  nutshell --reset             Remove Nutshell's settings, history, caches,
                               login item and shortcut registration
  nutshell --version           Print the version
  nutshell --help              Show this help
";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Cli {
    pub invoke: bool,
    pub files: Vec<PathBuf>,
    pub settings: bool,
    pub tab: Option<String>,
    pub background: bool,
}

impl Cli {
    /// Parse arguments (without argv[0]). Relative paths resolve against `cwd`.
    pub fn parse(args: &[String], cwd: Option<&Path>) -> Cli {
        let mut c = Cli::default();
        let mut only_files = false;
        for a in args {
            if only_files || !a.starts_with("--") {
                if let Some(p) = absolute(a, cwd) {
                    c.files.push(p);
                }
                continue;
            }
            match a.as_str() {
                "--" => only_files = true,
                "--invoke" => c.invoke = true,
                "--files" => {}
                "--settings" => c.settings = true,
                "--background" => c.background = true,
                // handled in main_entry (restart from Settings → About)
                other if other.starts_with("--restart-after=") => {}
                other => {
                    if let Some(tab) = other.strip_prefix("--tab=") {
                        c.settings = true;
                        c.tab = Some(tab.to_string());
                    } else {
                        log::warn!("ignoring unknown argument {other}");
                    }
                }
            }
        }
        c
    }
}

/// Resolve a path or file:// URI to an absolute path.
fn absolute(arg: &str, cwd: Option<&Path>) -> Option<PathBuf> {
    if arg.is_empty() {
        return None;
    }
    let p = if let Some(rest) = arg.strip_prefix("file://") {
        // file:///home/a%20b.pdf or file://localhost/...
        let rest = rest.strip_prefix("localhost").unwrap_or(rest);
        PathBuf::from(percent_decode(rest)?)
    } else {
        PathBuf::from(arg)
    };
    if p.is_absolute() {
        Some(p)
    } else {
        Some(cwd.map(Path::to_path_buf).or_else(|| std::env::current_dir().ok())?.join(p))
    }
}

fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn parses_flags_and_files() {
        let c = Cli::parse(&s(&["--files", "a.pdf", "/tmp/b c.png"]), Some(Path::new("/home/u")));
        assert_eq!(c.files, vec![PathBuf::from("/home/u/a.pdf"), PathBuf::from("/tmp/b c.png")]);
        assert!(!c.invoke);
        let c = Cli::parse(&s(&["--invoke"]), None);
        assert!(c.invoke && c.files.is_empty());
        let c = Cli::parse(&s(&["--tab=history"]), None);
        assert!(c.settings);
        assert_eq!(c.tab.as_deref(), Some("history"));
        assert_eq!(Cli::parse(&[], None), Cli::default());
    }

    #[test]
    fn decodes_file_uris() {
        let c = Cli::parse(&s(&["file:///home/u/My%20Report.pdf", "file://localhost/tmp/x.png"]), None);
        assert_eq!(c.files, vec![PathBuf::from("/home/u/My Report.pdf"), PathBuf::from("/tmp/x.png")]);
    }

    #[test]
    fn double_dash_ends_flags() {
        let c = Cli::parse(&s(&["--", "--weird-name.pdf"]), Some(Path::new("/d")));
        assert_eq!(c.files, vec![PathBuf::from("/d/--weird-name.pdf")]);
    }
}
