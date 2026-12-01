//! Release signing helper.
//!
//!   release-sign keygen <secret-key-path> <public-key-path>
//!   release-sign sign <secret-key-path> <file>...      (writes <file>.minisig)
//!   release-sign verify <public-key-path> <file>        (checks <file>.minisig)
//!
//! The secret key is always password-encrypted. The password comes from
//! NUTSHELL_SIGN_PASSWORD (CI secret) or, for local releases, from
//! `<secret-key>.password`, which keygen fills with random bytes (mode 0600).
//! Keep both outside the repository (default: ~/.config/nutshell-release/).

use std::fs;
use std::io::Cursor;
use std::path::Path;

fn die(msg: &str) -> ! {
    eprintln!("release-sign: {msg}");
    std::process::exit(1)
}

fn password_file(sk: &Path) -> std::path::PathBuf {
    let mut p = sk.as_os_str().to_owned();
    p.push(".password");
    p.into()
}

fn password(sk: &Path) -> String {
    std::env::var("NUTSHELL_SIGN_PASSWORD")
        .ok()
        .or_else(|| fs::read_to_string(password_file(sk)).ok().map(|s| s.trim().to_string()))
        .unwrap_or_else(|| die("set NUTSHELL_SIGN_PASSWORD or create <secret-key>.password"))
}

fn write_private(path: &Path, bytes: &[u8]) {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .unwrap_or_else(|e| die(&format!("{}: {e}", path.display())));
    f.write_all(bytes).unwrap();
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("keygen") if args.len() == 4 => {
            let (sk_path, pk_path) = (Path::new(&args[2]), Path::new(&args[3]));
            if sk_path.exists() {
                die("secret key already exists; refusing to overwrite");
            }
            if let Some(d) = sk_path.parent() {
                fs::create_dir_all(d).unwrap();
            }
            let pw = match std::env::var("NUTSHELL_SIGN_PASSWORD") {
                Ok(p) => p,
                Err(_) => {
                    let mut raw = [0u8; 32];
                    use std::io::Read;
                    fs::File::open("/dev/urandom").unwrap().read_exact(&mut raw).unwrap();
                    let p: String = raw.iter().map(|b| format!("{b:02x}")).collect();
                    write_private(&password_file(sk_path), p.as_bytes());
                    p
                }
            };
            let kp = minisign::KeyPair::generate_encrypted_keypair(Some(pw)).unwrap_or_else(|e| die(&e.to_string()));
            write_private(sk_path, &kp.sk.to_box(None).unwrap().to_bytes());
            fs::write(pk_path, kp.pk.to_base64()).unwrap();
            println!("public key: {}", kp.pk.to_base64());
        }
        Some("sign") if args.len() >= 4 => {
            let sk_box = minisign::SecretKeyBox::from_string(&fs::read_to_string(&args[2]).unwrap_or_else(|e| die(&e.to_string())))
                .unwrap_or_else(|e| die(&e.to_string()));
            let sk = sk_box.into_secret_key(Some(password(Path::new(&args[2])))).unwrap_or_else(|e| die(&e.to_string()));
            for file in &args[3..] {
                let data = fs::read(file).unwrap_or_else(|e| die(&format!("{file}: {e}")));
                let name = Path::new(file).file_name().unwrap().to_string_lossy();
                let sig = minisign::sign(None, &sk, Cursor::new(&data), Some(&format!("file:{name}")), None)
                    .unwrap_or_else(|e| die(&e.to_string()));
                fs::write(format!("{file}.minisig"), sig.to_string()).unwrap();
                println!("signed {file}");
            }
        }
        Some("verify") if args.len() == 4 => {
            let pk = minisign::PublicKey::from_base64(fs::read_to_string(&args[2]).unwrap().trim())
                .unwrap_or_else(|e| die(&e.to_string()));
            let sig = minisign::SignatureBox::from_string(&fs::read_to_string(format!("{}.minisig", args[3])).unwrap())
                .unwrap_or_else(|e| die(&e.to_string()));
            let data = fs::read(&args[3]).unwrap();
            minisign::verify(&pk, &sig, Cursor::new(&data), true, false, false).unwrap_or_else(|e| die(&e.to_string()));
            println!("signature OK");
        }
        _ => die("usage: keygen <sk> <pk> | sign <sk> <file>... | verify <pk> <file>"),
    }
}
