//! Keyboard accelerator parsing and normalisation.
//!
//! Nutshell's canonical form is human-readable: `Ctrl+Shift+K`, `Super+Space`.
//! GNOME stores GTK accelerators: `<Control><Shift>k`, `<Super>space`.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Accel {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub sup: bool,
    /// Normalised key name: lower-case letter/digit, or a canonical name
    /// such as "F5", "Space", "Return", "Print".
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AccelError {
    #[error("Press a key together with at least one modifier (Ctrl, Alt or Super).")]
    NoModifier,
    #[error("Choose a key to go with the modifiers.")]
    NoKey,
    #[error("“{0}” isn't a key Nutshell can use for a shortcut.")]
    UnknownKey(String),
}

const NAMED: &[(&str, &str)] = &[
    ("space", "Space"), ("return", "Return"), ("enter", "Return"), ("tab", "Tab"), ("escape", "Escape"),
    ("esc", "Escape"), ("backspace", "BackSpace"), ("delete", "Delete"), ("insert", "Insert"),
    ("home", "Home"), ("end", "End"), ("pageup", "Page_Up"), ("page_up", "Page_Up"), ("prior", "Page_Up"),
    ("pagedown", "Page_Down"), ("page_down", "Page_Down"), ("next", "Page_Down"), ("up", "Up"),
    ("down", "Down"), ("left", "Left"), ("right", "Right"), ("print", "Print"), ("pause", "Pause"),
    ("minus", "minus"), ("-", "minus"), ("equal", "equal"), ("=", "equal"), ("comma", "comma"), (",", "comma"),
    ("period", "period"), (".", "period"), ("slash", "slash"), ("/", "slash"), ("backslash", "backslash"),
    ("\\", "backslash"), ("semicolon", "semicolon"), (";", "semicolon"), ("apostrophe", "apostrophe"),
    ("'", "apostrophe"), ("grave", "grave"), ("`", "grave"), ("bracketleft", "bracketleft"), ("[", "bracketleft"),
    ("bracketright", "bracketright"), ("]", "bracketright"), ("above_tab", "Above_Tab"),
];

fn normalize_key(raw: &str) -> Result<String, AccelError> {
    let k = raw.trim();
    if k.is_empty() {
        return Err(AccelError::NoKey);
    }
    let lower = k.to_ascii_lowercase();
    if k.chars().count() == 1 {
        let c = k.chars().next().unwrap();
        if c.is_ascii_alphanumeric() {
            return Ok(c.to_ascii_lowercase().to_string());
        }
    }
    if let Some(n) = lower.strip_prefix('f') {
        if let Ok(n) = n.parse::<u8>() {
            if (1..=24).contains(&n) {
                return Ok(format!("F{n}"));
            }
        }
    }
    if let Some(d) = lower.strip_prefix("digit") {
        if d.len() == 1 && d.chars().all(|c| c.is_ascii_digit()) {
            return Ok(d.into());
        }
    }
    if let Some(l) = lower.strip_prefix("key") {
        if l.len() == 1 && l.chars().all(|c| c.is_ascii_alphabetic()) {
            return Ok(l.into());
        }
    }
    if let Some((_, canon)) = NAMED.iter().find(|(n, _)| *n == lower) {
        return Ok((*canon).into());
    }
    // Keep unusual but valid X keysyms (XF86..., KP_...) verbatim.
    if lower.starts_with("xf86") || lower.starts_with("kp_") {
        return Ok(k.into());
    }
    Err(AccelError::UnknownKey(k.into()))
}

fn display_key(key: &str) -> String {
    match key {
        k if k.len() == 1 => k.to_ascii_uppercase(),
        "Page_Up" => "PageUp".into(),
        "Page_Down" => "PageDown".into(),
        "BackSpace" => "Backspace".into(),
        "minus" => "-".into(),
        "equal" => "=".into(),
        "comma" => ",".into(),
        "period" => ".".into(),
        "slash" => "/".into(),
        "backslash" => "\\".into(),
        "semicolon" => ";".into(),
        "apostrophe" => "'".into(),
        "grave" => "`".into(),
        "bracketleft" => "[".into(),
        "bracketright" => "]".into(),
        other => other.into(),
    }
}

impl Accel {
    /// Parse the human form (`Ctrl+Shift+K`). The last component is the key.
    pub fn parse(s: &str) -> Result<Self, AccelError> {
        let parts: Vec<&str> = s.split('+').map(str::trim).collect();
        // "Ctrl++" style: trailing empty element means the key is '+', unsupported.
        let (mods, key) = parts.split_at(parts.len().saturating_sub(1));
        let mut a = Accel { ctrl: false, alt: false, shift: false, sup: false, key: String::new() };
        for m in mods {
            match m.to_ascii_lowercase().as_str() {
                "ctrl" | "control" | "primary" => a.ctrl = true,
                "alt" | "option" | "mod1" => a.alt = true,
                "shift" => a.shift = true,
                "super" | "meta" | "win" | "cmd" | "command" | "mod4" => a.sup = true,
                "" => return Err(AccelError::NoKey),
                other => return Err(AccelError::UnknownKey(other.into())),
            }
        }
        a.key = normalize_key(key.first().copied().unwrap_or(""))?;
        a.validate()?;
        Ok(a)
    }

    /// Parse a GTK accelerator (`<Primary><Shift>k`). Lenient: used for
    /// reading other applications' bindings for conflict checks.
    pub fn parse_gtk(s: &str) -> Option<Self> {
        let mut a = Accel { ctrl: false, alt: false, shift: false, sup: false, key: String::new() };
        let mut rest = s.trim();
        while let Some(stripped) = rest.strip_prefix('<') {
            let end = stripped.find('>')?;
            match stripped[..end].to_ascii_lowercase().as_str() {
                "primary" | "control" | "ctrl" | "ctl" => a.ctrl = true,
                "alt" | "mod1" => a.alt = true,
                "shift" | "shft" => a.shift = true,
                "super" | "mod4" | "meta" | "hyper" => a.sup = true,
                _ => {}
            }
            rest = &stripped[end + 1..];
        }
        a.key = normalize_key(rest).ok()?;
        Some(a)
    }

    pub fn validate(&self) -> Result<(), AccelError> {
        let is_fkey = self.key.starts_with('F') && self.key.len() > 1 && self.key[1..].parse::<u8>().is_ok();
        let special = is_fkey || self.key == "Print" || self.key.starts_with("XF86");
        if !(self.ctrl || self.alt || self.sup) && !special {
            return Err(AccelError::NoModifier);
        }
        Ok(())
    }

    pub fn to_gtk(&self) -> String {
        let mut s = String::new();
        if self.ctrl {
            s.push_str("<Control>");
        }
        if self.alt {
            s.push_str("<Alt>");
        }
        if self.shift {
            s.push_str("<Shift>");
        }
        if self.sup {
            s.push_str("<Super>");
        }
        s.push_str(&self.key);
        s
    }

    /// Format understood by the `global-hotkey` crate (in-process backend).
    pub fn to_hotkey(&self) -> String {
        let mut parts = vec![];
        if self.ctrl {
            parts.push("Control".to_string());
        }
        if self.alt {
            parts.push("Alt".into());
        }
        if self.shift {
            parts.push("Shift".into());
        }
        if self.sup {
            parts.push("Super".into());
        }
        let key = match self.key.as_str() {
            k if k.len() == 1 && k.chars().all(|c| c.is_ascii_digit()) => format!("Digit{k}"),
            k if k.len() == 1 => format!("Key{}", k.to_ascii_uppercase()),
            "Return" => "Enter".into(),
            "Page_Up" => "PageUp".into(),
            "Page_Down" => "PageDown".into(),
            "BackSpace" => "Backspace".into(),
            "Print" => "PrintScreen".into(),
            "minus" => "Minus".into(),
            "equal" => "Equal".into(),
            "comma" => "Comma".into(),
            "period" => "Period".into(),
            "slash" => "Slash".into(),
            "backslash" => "Backslash".into(),
            "semicolon" => "Semicolon".into(),
            "apostrophe" => "Quote".into(),
            "grave" => "Backquote".into(),
            "bracketleft" => "BracketLeft".into(),
            "bracketright" => "BracketRight".into(),
            "Up" => "ArrowUp".into(),
            "Down" => "ArrowDown".into(),
            "Left" => "ArrowLeft".into(),
            "Right" => "ArrowRight".into(),
            other => other.into(),
        };
        parts.push(key);
        parts.join("+")
    }
}

impl fmt::Display for Accel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut parts: Vec<String> = vec![];
        if self.sup {
            parts.push("Super".into());
        }
        if self.ctrl {
            parts.push("Ctrl".into());
        }
        if self.alt {
            parts.push("Alt".into());
        }
        if self.shift {
            parts.push("Shift".into());
        }
        parts.push(display_key(&self.key));
        write!(f, "{}", parts.join("+"))
    }
}

/// Shortcuts that common applications use; binding them globally would
/// break them everywhere. Returns a description if `a` is one.
pub fn common_app_conflict(a: &Accel) -> Option<&'static str> {
    let only_ctrl = a.ctrl && !a.alt && !a.sup && !a.shift;
    let ctrl_shift = a.ctrl && a.shift && !a.alt && !a.sup;
    match (only_ctrl, ctrl_shift, a.key.as_str()) {
        (true, _, "c") => Some("Copy"),
        (true, _, "v") => Some("Paste"),
        (true, _, "x") => Some("Cut"),
        (true, _, "z") => Some("Undo"),
        (true, _, "y") => Some("Redo"),
        (true, _, "a") => Some("Select all"),
        (true, _, "s") => Some("Save"),
        (true, _, "o") => Some("Open"),
        (true, _, "p") => Some("Print"),
        (true, _, "n") => Some("New window"),
        (true, _, "w") => Some("Close tab"),
        (true, _, "t") => Some("New tab"),
        (true, _, "q") => Some("Quit"),
        (true, _, "f") => Some("Find"),
        (true, _, "l") => Some("Location bar"),
        (true, _, "j") => Some("Downloads in web browsers"),
        (true, _, "h") => Some("History in web browsers / show hidden files"),
        (true, _, "r") => Some("Reload"),
        (_, true, "t") => Some("Reopen closed tab"),
        (_, true, "n") => Some("New folder / private window"),
        (_, true, "c") => Some("Copy in terminals"),
        (_, true, "v") => Some("Paste in terminals"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_display() {
        for (input, shown, gtk) in [
            ("Alt+Y", "Alt+Y", "<Alt>y"),
            ("ctrl+j", "Ctrl+J", "<Control>j"),
            ("Ctrl+Shift+K", "Ctrl+Shift+K", "<Control><Shift>k"),
            ("Super+Shift+C", "Super+Shift+C", "<Shift><Super>c"),
            ("Shift+Super+C", "Super+Shift+C", "<Shift><Super>c"),
            ("Ctrl+Alt+F5", "Ctrl+Alt+F5", "<Control><Alt>F5"),
            ("Super+space", "Super+Space", "<Super>Space"),
            ("Ctrl+Alt+KeyQ", "Ctrl+Alt+Q", "<Control><Alt>q"),
            ("Ctrl+Alt+Digit4", "Ctrl+Alt+4", "<Control><Alt>4"),
        ] {
            let a = Accel::parse(input).unwrap();
            assert_eq!(a.to_string(), shown, "{input}");
            assert_eq!(a.to_gtk(), gtk, "{input}");
            assert_eq!(Accel::parse(&a.to_string()).unwrap(), a, "roundtrip {input}");
            assert_eq!(Accel::parse_gtk(&a.to_gtk()).unwrap(), a, "gtk roundtrip {input}");
        }
    }

    #[test]
    fn requires_modifier() {
        assert_eq!(Accel::parse("K"), Err(AccelError::NoModifier));
        assert_eq!(Accel::parse("Shift+K"), Err(AccelError::NoModifier));
        assert!(Accel::parse("F9").is_ok());
        assert_eq!(Accel::parse("Ctrl+"), Err(AccelError::NoKey));
        assert!(matches!(Accel::parse("Ctrl+Banana"), Err(AccelError::UnknownKey(_))));
        assert!(matches!(Accel::parse("Hyperdrive+K"), Err(AccelError::UnknownKey(_))));
    }

    #[test]
    fn gtk_aliases_normalise() {
        let a = Accel::parse_gtk("<Primary><Super>d").unwrap();
        assert!(a.ctrl && a.sup && a.key == "d");
        assert_eq!(Accel::parse_gtk("<Ctrl><Shift><Alt>R").unwrap(), Accel::parse("Ctrl+Alt+Shift+R").unwrap());
        assert_eq!(Accel::parse_gtk("<Super>Above_Tab").unwrap().key, "Above_Tab");
        assert!(Accel::parse_gtk("<Super>").is_none());
    }

    #[test]
    fn tauri_format() {
        assert_eq!(Accel::parse("Ctrl+Shift+K").unwrap().to_hotkey(), "Control+Shift+KeyK");
        assert_eq!(Accel::parse("Alt+3").unwrap().to_hotkey(), "Alt+Digit3");
        assert_eq!(Accel::parse("Super+Space").unwrap().to_hotkey(), "Super+Space");
    }

    #[test]
    fn warns_on_common_app_shortcuts() {
        assert!(common_app_conflict(&Accel::parse("Ctrl+J").unwrap()).is_some());
        assert!(common_app_conflict(&Accel::parse("Ctrl+C").unwrap()).is_some());
        assert!(common_app_conflict(&Accel::parse("Super+Shift+C").unwrap()).is_none());
        assert!(common_app_conflict(&Accel::parse("Alt+Y").unwrap()).is_none());
    }
}
