//! Nutshell's platform-independent core: format detection, the conversion
//! engine and registry, conversion history, settings and the update checker.
//! No GUI or desktop-integration code lives here.

pub mod branding;
pub mod conversion;
pub mod diagnostics;
pub mod formats;
pub mod history;
pub mod settings;
pub mod updater;
