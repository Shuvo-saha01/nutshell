//! Shortcuts Windows itself reserves. `RegisterHotKey` fails for some of
//! them (Win+L, Ctrl+Alt+Del) and silently loses to the shell for others,
//! so the settings UI warns before the user picks one.

use crate::accel::Accel;
use crate::shortcut::ConflictInfo;

/// (accelerator in Nutshell's notation, what Windows does with it).
const RESERVED: &[(&str, &str)] = &[
    ("Ctrl+Alt+Delete", "Security options"),
    ("Ctrl+Shift+Escape", "Task Manager"),
    ("Ctrl+Escape", "Start menu"),
    ("Alt+Tab", "Switch windows"),
    ("Alt+Shift+Tab", "Switch windows"),
    ("Ctrl+Alt+Tab", "Switch windows"),
    ("Alt+F4", "Close window"),
    ("Alt+Escape", "Cycle windows"),
    ("Alt+Space", "Window menu"),
    ("Print", "Snipping Tool"),
    ("Super+A", "Quick Settings"),
    ("Super+B", "Focus the notification area"),
    ("Super+C", "Copilot"),
    ("Super+D", "Show desktop"),
    ("Super+E", "File Explorer"),
    ("Super+F", "Feedback Hub"),
    ("Super+G", "Game Bar"),
    ("Super+H", "Voice typing"),
    ("Super+I", "Settings"),
    ("Super+K", "Cast"),
    ("Super+L", "Lock the PC"),
    ("Super+M", "Minimise all windows"),
    ("Super+Shift+M", "Restore minimised windows"),
    ("Super+N", "Notification centre"),
    ("Super+O", "Lock screen orientation"),
    ("Super+P", "Project to a screen"),
    ("Super+Q", "Search"),
    ("Super+R", "Run"),
    ("Super+S", "Search"),
    ("Super+Shift+S", "Snipping Tool"),
    ("Super+Shift+R", "Snipping Tool video"),
    ("Super+T", "Cycle taskbar apps"),
    ("Super+U", "Accessibility settings"),
    ("Super+V", "Clipboard history"),
    ("Super+W", "Widgets"),
    ("Super+X", "Quick Link menu"),
    ("Super+Z", "Snap layouts"),
    ("Super+period", "Emoji panel"),
    ("Super+semicolon", "Emoji panel"),
    ("Super+comma", "Peek at desktop"),
    ("Super+Space", "Switch input language"),
    ("Super+Tab", "Task View"),
    ("Super+Print", "Save a screenshot"),
    ("Super+Pause", "System information"),
    ("Super+Home", "Minimise other windows"),
    ("Super+Escape", "Close Magnifier"),
    ("Super+equal", "Magnifier"),
    ("Super+minus", "Magnifier"),
    ("Super+Up", "Maximise window"),
    ("Super+Down", "Minimise window"),
    ("Super+Left", "Snap window left"),
    ("Super+Right", "Snap window right"),
    ("Super+Shift+Left", "Move window to the other monitor"),
    ("Super+Shift+Right", "Move window to the other monitor"),
    ("Super+Shift+Up", "Stretch window vertically"),
    ("Super+Ctrl+D", "New virtual desktop"),
    ("Super+Ctrl+F4", "Close virtual desktop"),
    ("Super+Ctrl+Left", "Previous virtual desktop"),
    ("Super+Ctrl+Right", "Next virtual desktop"),
    ("Super+Ctrl+Return", "Narrator"),
    ("Super+Ctrl+C", "Colour filters"),
    ("Super+Ctrl+Q", "Quick Assist"),
    ("Super+Alt+D", "Date and time"),
    ("Super+Alt+K", "Mute the microphone"),
    ("Super+Alt+R", "Game Bar recording"),
    ("Super+Alt+B", "Toggle HDR"),
    ("Super+Ctrl+Shift+B", "Restart the graphics driver"),
];

fn conflict(action: &str) -> ConflictInfo {
    ConflictInfo { source: "Windows".into(), action: action.into(), kind: "system" }
}

pub fn shortcut_conflicts(accel: &Accel) -> Vec<ConflictInfo> {
    let mut out: Vec<ConflictInfo> = RESERVED
        .iter()
        .filter(|(s, _)| Accel::parse(s).as_ref() == Ok(accel))
        .map(|(_, action)| conflict(action))
        .collect();
    // Win+1…9/0 (optionally with Shift, Ctrl or Alt) open/switch taskbar apps.
    let taskbar_digit = accel.sup
        && accel.key.len() == 1
        && accel.key.chars().all(|c| c.is_ascii_digit())
        && [accel.shift, accel.ctrl, accel.alt].iter().filter(|&&m| m).count() <= 1;
    if taskbar_digit {
        out.push(conflict("Open a taskbar app"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actions(s: &str) -> Vec<String> {
        shortcut_conflicts(&Accel::parse(s).unwrap()).into_iter().map(|c| c.action).collect()
    }

    #[test]
    fn every_entry_parses() {
        for (s, _) in RESERVED {
            assert!(Accel::parse(s).is_ok(), "{s}");
        }
    }

    #[test]
    fn well_known_system_shortcuts_conflict() {
        assert_eq!(actions("Super+L"), ["Lock the PC"]);
        assert_eq!(actions("Win+E"), ["File Explorer"]);
        assert_eq!(actions("Super+D"), ["Show desktop"]);
        assert_eq!(actions("Win+Shift+S"), ["Snipping Tool"]);
        assert_eq!(actions("Ctrl+Alt+Delete"), ["Security options"]);
        assert_eq!(actions("Alt+Tab"), ["Switch windows"]);
        assert_eq!(actions("Win+V"), ["Clipboard history"]);
        assert_eq!(actions("Win+."), ["Emoji panel"]);
        assert_eq!(actions("Win+3"), ["Open a taskbar app"]);
        assert_eq!(actions("Win+Shift+3"), ["Open a taskbar app"]);
        let c = &shortcut_conflicts(&Accel::parse("Super+L").unwrap())[0];
        assert_eq!((c.source.as_str(), c.kind), ("Windows", "system"));
    }

    #[test]
    fn free_combinations_do_not() {
        for s in ["Super+Shift+C", "Ctrl+Alt+K", "Alt+Y", "Super+Ctrl+Shift+3", "Ctrl+Shift+E"] {
            assert!(actions(s).is_empty(), "{s}");
        }
    }
}
