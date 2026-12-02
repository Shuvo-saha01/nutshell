//! Windows implementations: File Explorer selection (Shell COM), the
//! per-user context-menu entry and start-at-login (HKCU registry), shell
//! open/reveal and system shortcut conflicts.

pub mod explorer;
pub mod icons;
pub mod placement;
pub mod registry;
pub mod shell;
pub mod shortcuts;

pub use explorer::Explorer;
pub use registry::{autostart_enabled, install_integration, integration_status, set_autostart, toast_app_id};
pub use shell::{open, open_installer, open_uri, reveal};
pub use shortcuts::shortcut_conflicts;
