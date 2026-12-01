// Hide the console window on Windows release builds.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

//! Nutshell — convert the files selected in your file manager with one shortcut.

fn main() {
    nutshell_app::main_entry();
}
