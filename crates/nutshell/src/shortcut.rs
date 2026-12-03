//! Global shortcut: registers the user's accelerator with the right backend
//! (see `nutshell_platform::shortcut`) and records new ones from key events.

use std::rc::Rc;
use std::str::FromStr;

use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use nutshell_core::settings::DEFAULT_SHORTCUT;
use nutshell_platform::shortcut::{self as sc, Accel, Backend};
use nutshell_platform::{launcher_command, Environment};
use slint::platform::Key;

use crate::app::{on_ui, App};

pub struct State {
    pub backend: Backend,
    manager: Option<GlobalHotKeyManager>,
    registered: Option<HotKey>,
    pub ok: bool,
    pub message: Option<String>,
    pub recording: bool,
    pub record_error: Option<String>,
    pub partial: String,
    /// Super as the windowing system reports it; see `set_super_held`.
    super_held: bool,
}

impl State {
    pub fn new(env: &Environment) -> Self {
        State {
            backend: sc::backend_for(env),
            manager: None,
            registered: None,
            ok: false,
            message: None,
            recording: false,
            record_error: None,
            partial: String::new(),
            super_held: false,
        }
    }
}

pub fn invoke_command() -> String {
    launcher_command("--invoke")
}

/// Register `accel` with the backend; records the outcome in `State`.
fn register(app: &Rc<App>, accel: &Accel) -> Result<(), String> {
    let mut st = app.shortcut.borrow_mut();
    let res = match st.backend {
        Backend::Desktop => sc::register_desktop(accel, &invoke_command()),
        Backend::InProcess => register_in_process(&mut st, accel),
        Backend::Manual => Err(manual_message(app)),
    };
    st.ok = res.is_ok();
    st.message = res.as_ref().err().cloned();
    res
}

fn register_in_process(st: &mut State, accel: &Accel) -> Result<(), String> {
    if st.manager.is_none() {
        let m = GlobalHotKeyManager::new().map_err(|e| format!("Can't listen for global shortcuts here: {e}"))?;
        GlobalHotKeyEvent::set_event_handler(Some(|e: GlobalHotKeyEvent| {
            if e.state == HotKeyState::Pressed {
                on_ui(|app| crate::popup::open_from_selection(app, ""));
            }
        }));
        st.manager = Some(m);
    }
    let m = st.manager.as_ref().unwrap();
    if let Some(old) = st.registered.take() {
        let _ = m.unregister(old);
    }
    let hk = HotKey::from_str(&accel.to_hotkey()).map_err(|e| format!("Unsupported shortcut: {e}"))?;
    m.register(hk).map_err(|e| match e {
        global_hotkey::Error::AlreadyRegistered(_) => "Another application already uses this shortcut.".to_string(),
        other => format!("Couldn't register the shortcut: {other}"),
    })?;
    st.registered = Some(hk);
    Ok(())
}

fn unregister_temporarily(app: &Rc<App>) {
    let mut st = app.shortcut.borrow_mut();
    match st.backend {
        Backend::Desktop => {
            let _ = sc::unregister_desktop();
        }
        Backend::InProcess => {
            let hk = st.registered.take();
            if let (Some(m), Some(hk)) = (st.manager.as_ref(), hk) {
                let _ = m.unregister(hk);
            }
        }
        Backend::Manual => {}
    }
}

fn manual_message(app: &Rc<App>) -> String {
    format!(
        "{} on {} doesn't let apps register global shortcuts. Bind the command below in your desktop's keyboard settings.",
        if app.env.desktop.is_empty() { "This desktop".to_string() } else { app.env.desktop.replace(':', " / ") },
        if app.env.session == "wayland" { "Wayland" } else { &app.env.session }
    )
}

fn current_accel(app: &Rc<App>) -> Accel {
    Accel::parse(&app.settings.borrow().shortcut).unwrap_or_else(|_| Accel::parse(DEFAULT_SHORTCUT).unwrap())
}

pub fn apply_on_startup(app: &Rc<App>) {
    let accel = current_accel(app);
    let backend = app.shortcut.borrow().backend;
    if backend == Backend::Desktop {
        // Already registered (by us, earlier)? If the user re-bound our entry
        // in the desktop's own settings, adopt their choice.
        if let Some((Some(bound), cmd)) = sc::desktop_binding() {
            {
                if cmd == invoke_command() {
                    if bound != accel {
                        log::info!("adopting shortcut {bound} set in desktop settings");
                        let mut s = app.settings.borrow_mut();
                        s.shortcut = bound.to_string();
                        let snapshot = s.clone();
                        drop(s);
                        crate::app::save_settings(app, &snapshot);
                    }
                    let mut st = app.shortcut.borrow_mut();
                    st.ok = true;
                    st.message = None;
                    return;
                }
            }
        }
    }
    if let Err(e) = register(app, &accel) {
        log::warn!("shortcut {accel}: {e}");
    }
}

pub fn shutdown(app: &Rc<App>) {
    let mut st = app.shortcut.borrow_mut();
    let hk = st.registered.take();
    if let (Some(m), Some(hk)) = (st.manager.as_ref(), hk) {
        let _ = m.unregister(hk);
    }
    // The desktop keybinding intentionally stays: it starts Nutshell if needed.
}

pub fn backend_label(app: &Rc<App>) -> String {
    let st = app.shortcut.borrow();
    match (st.backend, st.ok) {
        (Backend::Desktop, true) => "Registered with the desktop — works even when Nutshell isn't running".into(),
        (Backend::Desktop, false) => "Couldn't register with the desktop".into(),
        (Backend::InProcess, true) => "Active while Nutshell is running".into(),
        (Backend::InProcess, false) => "Not active".into(),
        (Backend::Manual, _) => "Needs to be set up in your desktop's settings".into(),
    }
}

pub fn conflicts(app: &Rc<App>) -> Vec<sc::ConflictInfo> {
    let backend = app.shortcut.borrow().backend;
    sc::conflicts(&current_accel(app), backend)
}

// ---------------------------------------------------------------------------
// recording

pub fn start_recording(app: &Rc<App>) {
    unregister_temporarily(app);
    let mut st = app.shortcut.borrow_mut();
    st.recording = true;
    st.partial.clear();
    st.record_error = None;
}

pub fn cancel_recording(app: &Rc<App>) {
    if !app.shortcut.borrow().recording {
        return;
    }
    {
        let mut st = app.shortcut.borrow_mut();
        st.recording = false;
        st.partial.clear();
    }
    let accel = current_accel(app);
    let _ = register(app, &accel);
}

/// Track Super from the window's modifier state. GNOME keeps the Super key
/// press for itself (it may be opening Activities), so an app only learns that
/// Super is held from the modifier state sent with the next key. Slint derives
/// `modifiers.meta` from key presses alone and misses it.
pub fn set_super_held(app: &Rc<App>, held: bool) {
    app.shortcut.borrow_mut().super_held = held;
}

/// Handle a key press while recording. Returns true when recording finished.
pub fn record_key(app: &Rc<App>, text: &str, ctrl: bool, alt: bool, shift: bool, meta: bool) -> bool {
    let meta = meta || app.shortcut.borrow().super_held;
    let mods = |key: &str| {
        let mut parts = vec![];
        if meta {
            parts.push("Super");
        }
        if ctrl {
            parts.push("Ctrl");
        }
        if alt {
            parts.push("Alt");
        }
        if shift {
            parts.push("Shift");
        }
        parts.push(key);
        parts.join("+")
    };
    let Some(key) = key_name(text) else {
        // a modifier on its own: show what's held so far
        app.shortcut.borrow_mut().partial = mods("…");
        return false;
    };
    let accel = Accel { ctrl, alt, shift, sup: meta, key: key.clone() };
    if let Err(e) = accel.validate() {
        let mut st = app.shortcut.borrow_mut();
        st.record_error = Some(e.to_string());
        st.partial = mods(&key);
        return false;
    }
    {
        let mut st = app.shortcut.borrow_mut();
        st.recording = false;
        st.partial.clear();
        st.record_error = None;
    }
    set(app, accel);
    true
}

pub fn set(app: &Rc<App>, accel: Accel) {
    let name = accel.to_string();
    let result = register(app, &accel);
    if result.is_ok() || app.shortcut.borrow().backend == Backend::Manual {
        let mut s = app.settings.borrow_mut();
        s.shortcut = name.clone();
        let snapshot = s.clone();
        drop(s);
        crate::app::save_settings(app, &snapshot);
        if let Some(t) = app.tray.borrow().as_ref() {
            t.set_shortcut(name.into());
        }
    } else {
        // keep the previous, working shortcut
        let prev = current_accel(app);
        let err = result.err();
        let _ = register(app, &prev);
        let mut st = app.shortcut.borrow_mut();
        st.record_error = err;
    }
}

pub fn reset(app: &Rc<App>) {
    app.shortcut.borrow_mut().recording = false;
    set(app, Accel::parse(DEFAULT_SHORTCUT).unwrap());
}

/// Map Slint's key text to an accelerator key name; None for modifier keys.
fn key_name(text: &str) -> Option<String> {
    let mut chars = text.chars();
    let c = chars.next()?;
    if chars.next().is_some() {
        return Some(text.to_string());
    }
    let named: &[(Key, &str)] = &[
        (Key::Space, "Space"),
        (Key::Return, "Return"),
        (Key::Tab, "Tab"),
        (Key::Backspace, "BackSpace"),
        (Key::Delete, "Delete"),
        (Key::Insert, "Insert"),
        (Key::Home, "Home"),
        (Key::End, "End"),
        (Key::PageUp, "Page_Up"),
        (Key::PageDown, "Page_Down"),
        (Key::UpArrow, "Up"),
        (Key::DownArrow, "Down"),
        (Key::LeftArrow, "Left"),
        (Key::RightArrow, "Right"),
        (Key::Escape, "Escape"),
        (Key::F1, "F1"),
        (Key::F2, "F2"),
        (Key::F3, "F3"),
        (Key::F4, "F4"),
        (Key::F5, "F5"),
        (Key::F6, "F6"),
        (Key::F7, "F7"),
        (Key::F8, "F8"),
        (Key::F9, "F9"),
        (Key::F10, "F10"),
        (Key::F11, "F11"),
        (Key::F12, "F12"),
    ];
    let modifiers = [Key::Shift, Key::ShiftR, Key::Control, Key::ControlR, Key::Alt, Key::AltGr, Key::Meta, Key::MetaR];
    if modifiers.iter().any(|k| char::from(*k) == c) {
        return None;
    }
    if let Some((_, n)) = named.iter().find(|(k, _)| char::from(*k) == c) {
        return Some((*n).to_string());
    }
    // Ctrl+letter may arrive as an ASCII control character.
    if (1..=26).contains(&(c as u32)) && c != '\t' && c != '\r' && c != '\n' && c != '\u{8}' {
        return Some(((b'a' + c as u8 - 1) as char).to_string());
    }
    if c == ' ' {
        return Some("Space".into());
    }
    if c.is_ascii_alphanumeric() {
        return Some(c.to_ascii_lowercase().to_string());
    }
    Some(c.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_names() {
        assert_eq!(key_name("c").as_deref(), Some("c"));
        assert_eq!(key_name("C").as_deref(), Some("c"));
        assert_eq!(key_name("\u{3}").as_deref(), Some("c"));
        assert_eq!(key_name(" ").as_deref(), Some("Space"));
        assert_eq!(key_name(&char::from(Key::F5).to_string()).as_deref(), Some("F5"));
        assert_eq!(key_name(&char::from(Key::Shift).to_string()), None);
        assert_eq!(key_name(&char::from(Key::Meta).to_string()), None);
    }
}
