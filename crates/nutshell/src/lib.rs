//! Nutshell application crate: the Slint UI and its controllers.
//! `main.rs` is a thin entry point; `examples/snapshots.rs` renders the UI
//! offscreen for visual checks.

pub mod app;
pub mod cli;
pub mod popup;
pub mod settings_ui;
pub mod shortcut;
pub mod util;

slint::include_modules!();

use nutshell_platform::single_instance::{self, Request};

/// Process entry point (also handles --help/--version/--reset).
pub fn main_entry() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn,nutshell=info,nutshell_app=info,nutshell_core=info,nutshell_platform=info")).init();

    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print!("{}", cli::HELP);
        return;
    }
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("{} {}", nutshell_core::branding::PRODUCT_NAME, env!("CARGO_PKG_VERSION"));
        return;
    }
    if args.iter().any(|a| a == "--reset") {
        let removed = app::reset_user_data();
        if removed.is_empty() {
            println!("Nothing to remove.");
        } else {
            println!("Removed:");
            for r in removed {
                println!("  {r}");
            }
        }
        return;
    }
    #[cfg(unix)]
    if unsafe { libc::geteuid() } == 0 {
        eprintln!("Nutshell must not run as root. Run it as your normal user.");
        std::process::exit(1);
    }

    // Fast path for the shortcut: hand the request to the running instance
    // before initialising any GUI.
    let token = single_instance::activation_token();
    let cwd = std::env::current_dir().ok();
    if single_instance::forward(&Request { args: args.clone(), activation_token: token.clone(), cwd: cwd.clone() }) {
        return;
    }

    let cli = cli::Cli::parse(&args, cwd.as_deref());
    if let Err(e) = app::run(cli, token) {
        log::error!("{e}");
        eprintln!("Nutshell couldn't start: {e}");
        std::process::exit(1);
    }
}
