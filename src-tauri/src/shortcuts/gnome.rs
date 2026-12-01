//! GNOME global shortcut via a settings-daemon *custom keybinding*.
//!
//! GNOME (46 and earlier) does not implement the
//! `org.freedesktop.portal.GlobalShortcuts` portal, and Wayland doesn't let
//! applications grab keys. The supported mechanism is a custom keybinding:
//! gnome-settings-daemon listens for the key (Wayland *and* X11) and runs
//! `nutshell --invoke`, which forwards to the running instance over D-Bus.

use gio::prelude::*;
use serde::Serialize;

use super::accel::Accel;

const MEDIA_KEYS: &str = "org.gnome.settings-daemon.plugins.media-keys";
const CUSTOM: &str = "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding";
pub const OUR_PATH: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/nutshell/";
const NAME: &str = "Nutshell — convert selected files";

/// Keybinding schemas that may hold conflicting shortcuts.
const SCHEMAS: &[(&str, &str)] = &[
    ("org.gnome.desktop.wm.keybindings", "Windows"),
    ("org.gnome.shell.keybindings", "GNOME Shell"),
    ("org.gnome.mutter.keybindings", "Window management"),
    ("org.gnome.mutter.wayland.keybindings", "Window management"),
    ("org.gnome.settings-daemon.plugins.media-keys", "System"),
];

fn schema(id: &str) -> Option<gio::SettingsSchema> {
    gio::SettingsSchemaSource::default()?.lookup(id, true)
}

pub fn available() -> bool {
    schema(MEDIA_KEYS).is_some() && schema(CUSTOM).is_some()
}

fn custom_list(mk: &gio::Settings) -> Vec<String> {
    mk.strv("custom-keybindings").iter().map(|s| s.to_string()).collect()
}

pub fn register(accel: &Accel, command: &str) -> Result<(), String> {
    if !available() {
        return Err("GNOME keybinding settings are not available on this system.".into());
    }
    let ours = gio::Settings::with_path(CUSTOM, OUR_PATH);
    let err = |e: glib::BoolError| e.to_string();
    ours.set_string("name", NAME).map_err(err)?;
    ours.set_string("command", command).map_err(err)?;
    ours.set_string("binding", &accel.to_gtk()).map_err(err)?;
    let mk = gio::Settings::new(MEDIA_KEYS);
    let mut list = custom_list(&mk);
    if !list.iter().any(|p| p == OUR_PATH) {
        list.push(OUR_PATH.to_string());
        let refs: Vec<&str> = list.iter().map(String::as_str).collect();
        mk.set_strv("custom-keybindings", refs.as_slice()).map_err(err)?;
    }
    gio::Settings::sync();
    Ok(())
}

pub fn unregister() -> Result<(), String> {
    if !available() {
        return Ok(());
    }
    let mk = gio::Settings::new(MEDIA_KEYS);
    let list: Vec<String> = custom_list(&mk).into_iter().filter(|p| p != OUR_PATH).collect();
    let refs: Vec<&str> = list.iter().map(String::as_str).collect();
    mk.set_strv("custom-keybindings", refs.as_slice()).map_err(|e| e.to_string())?;
    let ours = gio::Settings::with_path(CUSTOM, OUR_PATH);
    for k in ["name", "command", "binding"] {
        ours.reset(k);
    }
    gio::Settings::sync();
    Ok(())
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Registered {
    pub binding: String,
    pub command: String,
}

pub fn current() -> Option<Registered> {
    if !available() {
        return None;
    }
    let mk = gio::Settings::new(MEDIA_KEYS);
    if !custom_list(&mk).iter().any(|p| p == OUR_PATH) {
        return None;
    }
    let ours = gio::Settings::with_path(CUSTOM, OUR_PATH);
    let binding = ours.string("binding").to_string();
    if binding.is_empty() {
        return None;
    }
    Some(Registered { binding, command: ours.string("command").to_string() })
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Conflict {
    pub source: String,
    pub action: String,
}

fn humanize(key: &str) -> String {
    let s = key.replace('-', " ");
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => s,
    }
}

fn bindings_of(v: &glib::Variant) -> Vec<String> {
    if let Some(list) = v.get::<Vec<String>>() {
        list
    } else if let Some(s) = v.get::<String>() {
        vec![s]
    } else {
        vec![]
    }
}

/// Find existing GNOME shortcuts using the same key combination.
pub fn conflicts(accel: &Accel) -> Vec<Conflict> {
    let mut out = vec![];
    for (id, label) in SCHEMAS {
        let Some(sch) = schema(id) else { continue };
        let settings = gio::Settings::new(id);
        for key in sch.list_keys() {
            let key = key.to_string();
            if key == "custom-keybindings" {
                continue;
            }
            let v = settings.value(&key);
            for b in bindings_of(&v) {
                if Accel::parse_gtk(&b).as_ref() == Some(accel) {
                    out.push(Conflict { source: label.to_string(), action: humanize(&key) });
                }
            }
        }
    }
    if available() {
        let mk = gio::Settings::new(MEDIA_KEYS);
        for path in custom_list(&mk) {
            if path == OUR_PATH {
                continue;
            }
            let c = gio::Settings::with_path(CUSTOM, &path);
            if Accel::parse_gtk(&c.string("binding")).as_ref() == Some(accel) {
                out.push(Conflict { source: "Custom shortcut".into(), action: c.string("name").to_string() });
            }
        }
    }
    out
}
