//! Checks a release directory produced by `scripts/release.sh` with the same
//! code the app uses to accept an update: the manifest is fetched and parsed
//! by `updater::check_url`, this platform's package is downloaded and verified
//! by `updater::download_verified` (SHA-256 + minisign), and every other
//! platform's artifact is checked with `updater::verify`.
//!
//! Ignored by default because it needs a built release:
//!
//!   NUTSHELL_RELEASE_DIR=release/1.0.0 \
//!     cargo test -p nutshell-core --test release_manifest -- --ignored --nocapture
//!
//! The public key compiled into the app (keys/nutshell-release.pub) is used
//! unless NUTSHELL_RELEASE_PUBKEY_FILE points at another one (throwaway test keys).

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::Arc;

use nutshell_core::{branding, updater};

/// Serves files from `dir` over loopback HTTP (the updater only accepts
/// HTTPS or loopback HTTP).
fn serve_dir(dir: PathBuf) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let dir = Arc::new(dir);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let dir = dir.clone();
            std::thread::spawn(move || {
                let mut s = stream;
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let name = req.split_whitespace().nth(1).unwrap_or("/").trim_start_matches('/').to_string();
                let body = (!name.contains("..") && !name.contains('/')).then(|| std::fs::read(dir.join(&name)).ok()).flatten();
                match body {
                    Some(b) => {
                        let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b.len());
                        let _ = s.write_all(&b);
                    }
                    None => {
                        let _ = write!(s, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    }
                }
            });
        }
    });
    base
}

fn file_name(url: &str) -> &str {
    url.rsplit('/').next().unwrap_or(url)
}

#[test]
#[ignore = "needs a release directory: set NUTSHELL_RELEASE_DIR"]
fn release_directory_verifies_with_the_app_updater() {
    let dir = PathBuf::from(std::env::var("NUTSHELL_RELEASE_DIR").expect("set NUTSHELL_RELEASE_DIR"));
    let dir = std::fs::canonicalize(&dir).unwrap_or(dir);
    let public_key = match std::env::var("NUTSHELL_RELEASE_PUBKEY_FILE") {
        Ok(p) => std::fs::read_to_string(p).expect("read public key file"),
        Err(_) => branding::UPDATE_PUBLIC_KEY.to_string(),
    };

    let raw = std::fs::read(dir.join("latest.json")).expect("latest.json in release dir");
    let manifest: updater::Manifest = serde_json::from_slice(&raw).expect("latest.json parses as updater::Manifest");
    assert!(!manifest.platforms.is_empty(), "no platforms in latest.json");
    let tag = format!("v{}", manifest.version.trim_start_matches('v'));

    // Every artifact: URL shape, size, checksum and signature.
    for (key, art) in &manifest.platforms {
        assert!(art.url.starts_with(&format!("{}/download/{tag}/", branding::RELEASES_PAGE)), "{key}: unexpected url {}", art.url);
        assert!(updater::url_allowed(&art.url), "{key}: url not allowed by the updater");
        let data = std::fs::read(dir.join(file_name(&art.url))).unwrap_or_else(|e| panic!("{key}: {e}"));
        assert_eq!(art.size, data.len() as u64, "{key}: size mismatch");
        updater::verify(&data, art, &public_key).unwrap_or_else(|e| panic!("{key}: {e}"));
        println!("verified {key}: {} ({} bytes)", file_name(&art.url), data.len());
    }

    // The full in-app path for this platform: check, then download + verify.
    let key = updater::platform_key();
    if !manifest.platforms.contains_key(&key) {
        println!("no artifact for {key}; skipped the download check");
        return;
    }
    let base = serve_dir(dir.clone());
    let info = updater::check_url(&format!("{base}/latest.json")).expect("check_url");
    assert_eq!(info.latest, manifest.version.trim_start_matches('v'));
    let mut art = info.artifact.expect("artifact for this platform");
    art.url = format!("{base}/{}", file_name(&art.url));
    let out = tempfile::tempdir().unwrap();
    let path = updater::download_verified(&art, &info.latest, out.path(), &public_key, |_, _| {}).expect("download_verified");
    println!("download_verified OK for {key}: {}", path.display());
}
