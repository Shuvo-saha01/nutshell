//! macOS: opening files and links with `open`, and start on login through a
//! per-user LaunchAgent. No global shortcut or Finder selection yet.

use std::path::{Path, PathBuf};
use std::process::Command;

const AGENT_LABEL: &str = "io.github.raunaksahahere.Nutshell";

/// Run `open` with `args` without blocking; the child is reaped off-thread.
fn run_open(args: Vec<std::ffi::OsString>) {
    match Command::new("/usr/bin/open").args(&args).spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
        Err(e) => log::warn!("open {args:?}: {e}"),
    }
}

pub fn open(path: &Path) {
    run_open(vec![path.into()]);
}

pub fn reveal(path: &Path) {
    run_open(vec!["-R".into(), path.into()]);
}

pub fn open_uri(url: &str) {
    run_open(vec![url.into()]);
}

fn agent_path() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join("Library/LaunchAgents").join(format!("{AGENT_LABEL}.plist")))
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

pub fn set_autostart(enabled: bool) -> std::io::Result<()> {
    let Some(path) = agent_path() else { return Ok(()) };
    if !enabled {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            r => r,
        };
    }
    let exe = crate::env::launcher_path();
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{AGENT_LABEL}</string>
  <key>ProgramArguments</key>
  <array><string>{}</string><string>--background</string></array>
  <key>RunAtLoad</key><true/>
  <key>ProcessType</key><string>Interactive</string>
</dict>
</plist>
"#,
        xml_escape(&exe.to_string_lossy())
    );
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&path, plist)
}

pub fn autostart_enabled() -> bool {
    agent_path().is_some_and(|p| p.exists())
}

#[cfg(test)]
mod tests {
    #[test]
    fn escapes_paths_for_the_plist() {
        assert_eq!(super::xml_escape("/A & B/<x>"), "/A &amp; B/&lt;x&gt;");
    }
}
