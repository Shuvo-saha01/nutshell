//! "Convert with Nutshell…" in Thunar's right-click menu (Xfce).
//!
//! Thunar has no folder for system-wide actions: its custom actions live in
//! the user's `~/.config/Thunar/uca.xml`. Adding ours is therefore opt-in
//! (Settings → Integrations) and touches only our own `<action>` entry,
//! found by its unique id; everything else in the file is kept as it is.

use std::path::PathBuf;

const ID: &str = "nutshell-convert";

pub fn installed() -> bool {
    which::which("thunar").is_ok()
}

pub fn uca_path() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("Thunar").join("uca.xml")
}

pub fn has_action() -> bool {
    std::fs::read_to_string(uca_path()).map(|t| t.contains(&format!("<unique-id>{ID}</unique-id>"))).unwrap_or(false)
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Our action. `extensions` (lower-case, without dots) become Thunar's file
/// name patterns, in both cases since Thunar matches them as written.
fn action_xml(extensions: &[&str]) -> String {
    let mut patterns: Vec<String> = vec![];
    for e in extensions {
        patterns.push(format!("*.{e}"));
        patterns.push(format!("*.{}", e.to_uppercase()));
    }
    format!(
        "<action>\n\t<icon>io.github.raunaksahahere.Nutshell</icon>\n\t<name>Convert with Nutshell…</name>\n\t<submenu></submenu>\n\t<unique-id>{ID}</unique-id>\n\t<command>nutshell --files %F</command>\n\t<description>Convert the selected files to another format</description>\n\t<range>*</range>\n\t<patterns>{}</patterns>\n\t<audio-files/>\n\t<image-files/>\n\t<other-files/>\n\t<text-files/>\n\t<video-files/>\n</action>\n",
        escape(&patterns.join(";"))
    )
}

/// `uca.xml` with our action added (replacing an older copy of it).
pub fn with_action(existing: Option<&str>, extensions: &[&str]) -> String {
    let base = without_action(existing.unwrap_or("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<actions>\n</actions>\n"));
    let action = action_xml(extensions);
    match base.rfind("</actions>") {
        Some(i) => format!("{}{action}{}", &base[..i], &base[i..]),
        None => format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<actions>\n{action}</actions>\n"),
    }
}

/// `uca.xml` without our action.
pub fn without_action(text: &str) -> String {
    let marker = format!("<unique-id>{ID}</unique-id>");
    let Some(at) = text.find(&marker) else { return text.to_string() };
    let (Some(start), Some(end)) = (text[..at].rfind("<action>"), text[at..].find("</action>")) else {
        return text.to_string();
    };
    let mut end = at + end + "</action>".len();
    if text[end..].starts_with('\n') {
        end += 1;
    }
    format!("{}{}", &text[..start], &text[end..])
}

fn write(text: &str) -> std::io::Result<()> {
    let path = uca_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("xml.nutshell-tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, &path)
}

pub fn add_action(extensions: &[&str]) -> std::io::Result<()> {
    let existing = std::fs::read_to_string(uca_path()).ok();
    write(&with_action(existing.as_deref(), extensions))
}

pub fn remove_action() -> std::io::Result<()> {
    match std::fs::read_to_string(uca_path()) {
        Ok(t) => write(&without_action(&t)),
        Err(_) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const THEIRS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<actions>\n<action>\n\t<unique-id>1-1</unique-id>\n\t<command>exo-open --launch TerminalEmulator</command>\n</action>\n</actions>\n";

    #[test]
    fn adds_once_and_keeps_other_actions() {
        let once = with_action(Some(THEIRS), &["pdf", "png"]);
        assert!(once.contains("exo-open") && once.contains("*.pdf;*.PDF;*.png;*.PNG"));
        let twice = with_action(Some(&once), &["pdf", "png"]);
        assert_eq!(twice.matches(ID).count(), 1);
        assert!(twice.trim_end().ends_with("</actions>"));
    }

    #[test]
    fn removes_only_ours() {
        let added = with_action(Some(THEIRS), &["pdf"]);
        assert_eq!(without_action(&added), THEIRS);
        assert_eq!(without_action(THEIRS), THEIRS);
    }

    #[test]
    fn creates_a_file_when_there_is_none() {
        let fresh = with_action(None, &["pdf"]);
        assert!(fresh.starts_with("<?xml") && fresh.contains("<actions>") && fresh.contains(ID));
    }
}
