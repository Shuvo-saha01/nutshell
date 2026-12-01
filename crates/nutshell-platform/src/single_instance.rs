//! Single-instance handling over a local socket (Unix domain socket in the
//! user's private runtime dir on Linux, a per-user named pipe on Windows).
//!
//! `nutshell --invoke` (run by the shortcut) must be fast: before any GUI
//! initialisation, a new process tries to hand its request to the running
//! instance and exits if that works. The caller's activation token
//! (XDG_ACTIVATION_TOKEN on Wayland, DESKTOP_STARTUP_ID on X11) travels
//! with the request so the running instance may take focus.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;

use interprocess::local_socket::{prelude::*, GenericFilePath, ListenerOptions, Stream};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Request {
    pub args: Vec<String>,
    pub activation_token: String,
    pub cwd: Option<PathBuf>,
}

pub fn activation_token() -> String {
    std::env::var("XDG_ACTIVATION_TOKEN")
        .or_else(|_| std::env::var("DESKTOP_STARTUP_ID"))
        .unwrap_or_default()
}

pub fn socket_path() -> PathBuf {
    #[cfg(windows)]
    {
        let user = std::env::var("USERNAME").unwrap_or_else(|_| "user".into());
        let safe: String = user.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        PathBuf::from(format!(r"\\.\pipe\nutshell-{safe}"))
    }
    #[cfg(not(windows))]
    {
        let dir = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join(format!("nutshell-{}", unsafe { libc::getuid() })));
        dir.join("nutshell").join("instance.sock")
    }
}

/// Send the request to a running instance. True if it was accepted.
pub fn forward(req: &Request) -> bool {
    forward_to(&socket_path(), req)
}

pub fn forward_to(path: &std::path::Path, req: &Request) -> bool {
    let Ok(name) = path.to_fs_name::<GenericFilePath>() else { return false };
    let Ok(mut conn) = Stream::connect(name) else { return false };
    let mut line = serde_json::to_string(req).unwrap_or_default();
    line.push('\n');
    if conn.write_all(line.as_bytes()).is_err() {
        return false;
    }
    // Wait for the acknowledgement so we know it was handled.
    let mut ack = String::new();
    BufReader::new(conn).read_line(&mut ack).is_ok() && ack.trim() == "ok"
}

pub enum Claim {
    /// We are the primary instance; the listener runs until process exit.
    Primary,
    /// Another instance is running (and has been given our request).
    Forwarded,
}

/// Become the primary instance, or forward `req` to the existing one.
/// `handler` runs on a background thread for each forwarded request.
pub fn claim(req: &Request, handler: impl Fn(Request) + Send + 'static) -> std::io::Result<Claim> {
    claim_at(socket_path(), req, handler)
}

pub fn claim_at(path: PathBuf, req: &Request, handler: impl Fn(Request) + Send + 'static) -> std::io::Result<Claim> {
    if forward_to(&path, req) {
        return Ok(Claim::Forwarded);
    }
    #[cfg(unix)]
    {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
        }
        // Nobody answered, so any socket file left behind is stale.
        let _ = std::fs::remove_file(&path);
    }
    let name = path.as_path().to_fs_name::<GenericFilePath>()?;
    let listener = match ListenerOptions::new().name(name).create_sync() {
        Ok(l) => l,
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
            // Lost a start-up race with another new instance.
            return if forward_to(&path, req) { Ok(Claim::Forwarded) } else { Err(e) };
        }
        Err(e) => return Err(e),
    };
    std::thread::Builder::new().name("nutshell-ipc".into()).spawn(move || {
        for conn in listener.incoming().flatten() {
            let mut reader = BufReader::new(conn);
            let mut line = String::new();
            if reader.read_line(&mut line).is_err() || line.len() > 1 << 20 {
                continue;
            }
            match serde_json::from_str::<Request>(&line) {
                Ok(r) => {
                    let _ = reader.get_mut().write_all(b"ok\n");
                    handler(r);
                }
                Err(_) => {
                    let _ = reader.get_mut().write_all(b"error\n");
                }
            }
        }
    })?;
    Ok(Claim::Primary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn second_instance_forwards_to_first() {
        let dir = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        let path = dir.path().join("i.sock");
        #[cfg(windows)]
        let path = PathBuf::from(format!(r"\\.\pipe\nutshell-test-{}", std::process::id()));
        let first = Request { args: vec!["nutshell".into()], activation_token: String::new(), cwd: None };
        let (tx, rx) = mpsc::channel();
        assert!(matches!(claim_at(path.clone(), &first, move |r| tx.send(r).unwrap()).unwrap(), Claim::Primary));

        let second = Request {
            args: vec!["nutshell".into(), "--files".into(), "/tmp/a b.pdf".into()],
            activation_token: "tok-123".into(),
            cwd: Some("/home".into()),
        };
        assert!(matches!(claim_at(path.clone(), &second, |_| panic!("not primary")).unwrap(), Claim::Forwarded));
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap(), second);
        drop(dir);
    }

    #[cfg(unix)]
    #[test]
    fn stale_socket_file_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("stale.sock");
        std::fs::write(&path, "").unwrap();
        let req = Request { args: vec![], activation_token: String::new(), cwd: None };
        assert!(matches!(claim_at(path, &req, |_| {}).unwrap(), Claim::Primary));
    }
}
