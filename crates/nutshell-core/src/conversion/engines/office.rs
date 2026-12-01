//! LibreOffice headless conversions.
//!
//! LibreOffice refuses to start a second instance on the same user profile,
//! so if the user has LibreOffice open a naive `soffice --convert-to` silently
//! does nothing. We use a dedicated profile under ~/.cache/nutshell
//! (%LOCALAPPDATA%\Nutshell on Windows) and serialise conversions through
//! a mutex.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use once_cell::sync::Lazy;
use tokio::sync::Mutex;

use crate::conversion::process::{self, Spec};
use crate::conversion::{ConvertError, Ctx, Produced};

static LOCK: Lazy<Mutex<()>> = Lazy::new(|| Mutex::new(()));

fn profile_url() -> String {
    let dir = dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join(crate::branding::DATA_DIR_NAME)
        .join("libreoffice-profile");
    let _ = std::fs::create_dir_all(&dir);
    file_url(&dir)
}

/// `file://` URL for an absolute path, as LibreOffice's `-env:` options
/// expect: `file:///home/a%20b` on Unix, `file:///C:/Users/a%20b` on Windows.
pub fn file_url(p: &Path) -> String {
    format!("file://{}", percent_encode_path(p))
}

#[cfg(unix)]
fn percent_encode_path(p: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    percent_encode(p.as_os_str().as_bytes(), b"/-_.~")
}

#[cfg(windows)]
fn percent_encode_path(p: &Path) -> String {
    let raw = p.to_string_lossy();
    // Verbatim paths (as returned by fs::canonicalize) aren't valid in URLs.
    let plain = match raw.strip_prefix(r"\\?\UNC\") {
        Some(unc) => format!(r"\\{unc}"),
        None => raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string(),
    };
    let text = plain.replace('\\', "/");
    // `C:/x` becomes `/C:/x` (after an empty URL host); for a UNC path
    // `//server/share` the server is the host.
    let text = text.strip_prefix("//").map(str::to_string).unwrap_or_else(|| format!("/{text}"));
    percent_encode(text.as_bytes(), b"/-_.~:")
}

fn percent_encode(bytes: &[u8], keep: &[u8]) -> String {
    let mut s = String::new();
    for &b in bytes {
        if b.is_ascii_alphanumeric() || keep.contains(&b) {
            s.push(b as char);
        } else {
            s.push_str(&format!("%{b:02X}"));
        }
    }
    s
}

/// LibreOffice `--convert-to` argument for a target, given the source family.
fn export_filter(from: &str, to: &str) -> String {
    let spreadsheet = matches!(from, "xlsx" | "xls" | "ods" | "csv");
    let presentation = matches!(from, "pptx" | "ppt" | "odp");
    match to {
        "pdf" if from == "svg" => "pdf:draw_pdf_Export".into(),
        "pdf" if spreadsheet => "pdf:calc_pdf_Export".into(),
        "pdf" if presentation => "pdf:impress_pdf_Export".into(),
        "pdf" => "pdf:writer_pdf_Export".into(),
        "txt" => "txt:Text (encoded):UTF8".into(),
        "html" if spreadsheet => "html:HTML (StarCalc)".into(),
        "html" => "html:HTML (StarWriter):EmbedImages".into(),
        "docx" => "docx:MS Word 2007 XML".into(),
        "doc" => "doc:MS Word 97".into(),
        "odt" => "odt:writer8".into(),
        "rtf" => "rtf:Rich Text Format".into(),
        "epub" => "epub:EPUB".into(),
        "xlsx" => "xlsx:Calc MS Excel 2007 XML".into(),
        "xls" => "xls:MS Excel 97".into(),
        "ods" => "ods:calc8".into(),
        "pptx" => "pptx:Impress MS PowerPoint 2007 XML".into(),
        "ppt" => "ppt:MS PowerPoint 97".into(),
        "odp" => "odp:impress8".into(),
        other => other.into(),
    }
}

/// Import filter override, where LibreOffice's auto-detection picks the
/// wrong application or encoding.
fn import_filter(from: &str, to: &str, input: &Path) -> Option<String> {
    match from {
        // Without this, PDFs open in Draw and can't be exported to Writer formats.
        "pdf" if matches!(to, "docx" | "odt" | "doc" | "rtf") => Some("writer_pdf_import".into()),
        // Open HTML as a Writer document rather than Writer/Web.
        "html" => Some("HTML (StarWriter)".into()),
        "md" => Some("HTML (StarWriter)".into()),
        "txt" => Some("Text (encoded):UTF8".into()),
        "csv" => Some(format!("CSV:{},34,76,1", csv_separator_code(input))),
        _ => None,
    }
}

/// Guess the CSV field separator (as a LibreOffice token: ASCII code).
pub fn csv_separator_code(input: &Path) -> u8 {
    crate::conversion::engines::sheet::sniff_delimiter(input)
}

pub async fn convert(ctx: &Ctx, input: &Path, from: &str, to: &str) -> Result<Vec<Produced>, ConvertError> {
    let outdir = ctx.subdir(&format!("office-{to}"))?;
    ctx.report(None, "Waiting for LibreOffice");
    let _guard = LOCK.lock().await;
    ctx.check()?;
    ctx.report(None, "Converting with LibreOffice");

    let mut args: Vec<OsString> = vec![
        format!("-env:UserInstallation={}", profile_url()).into(),
        "--headless".into(),
        "--invisible".into(),
        "--nologo".into(),
        "--norestore".into(),
        "--nodefault".into(),
        "--nolockcheck".into(),
        "--convert-to".into(),
        export_filter(from, to).into(),
    ];
    if let Some(f) = import_filter(from, to, input) {
        args.push(format!("--infilter={f}").into());
    }
    args.push("--outdir".into());
    args.push(outdir.clone().into());
    args.push(input.as_os_str().to_owned());

    let spec = Spec::new("soffice").args(args).timeout(Duration::from_secs(15 * 60)).cwd(&ctx.work);
    // Headless rendering without a display server; Windows has only its own
    // VCL backend and needs no display.
    #[cfg(unix)]
    let spec = spec.env("SAL_USE_VCLPLUGIN", "svp");
    let out = process::run(spec, &ctx.cancel, |_| {}).await?;

    let produced = find_output(&outdir, to);
    match produced {
        Some(p) if std::fs::metadata(&p).map(|m| m.len() > 0).unwrap_or(false) => Ok(Produced::single(p)),
        _ => {
            let tail = process::tail(&out.stderr);
            let message = if tail.contains("password") || tail.contains("Password") {
                "This document is password-protected. Remove the password and try again."
            } else {
                "LibreOffice couldn't convert this file. It may be damaged, password-protected, or use features LibreOffice can't read."
            };
            Err(ConvertError::engine(message, format!("exit={:?} {tail}", out.status.code())))
        }
    }
}

fn find_output(dir: &Path, to: &str) -> Option<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    found.sort();
    found
        .iter()
        .find(|p| p.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case(to)).unwrap_or(false))
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_pick_right_application() {
        assert_eq!(export_filter("xlsx", "pdf"), "pdf:calc_pdf_Export");
        assert_eq!(export_filter("pptx", "pdf"), "pdf:impress_pdf_Export");
        assert_eq!(export_filter("docx", "pdf"), "pdf:writer_pdf_Export");
        assert_eq!(import_filter("pdf", "docx", Path::new("/x.pdf")).as_deref(), Some("writer_pdf_import"));
        assert_eq!(import_filter("docx", "pdf", Path::new("/x.docx")), None);
    }

    #[cfg(unix)]
    #[test]
    fn profile_path_is_url_encoded() {
        assert_eq!(percent_encode_path(Path::new("/home/a b/ç")), "/home/a%20b/%C3%A7");
    }

    #[cfg(windows)]
    #[test]
    fn profile_path_is_url_encoded() {
        assert_eq!(file_url(Path::new(r"C:\Users\a b\ç")), "file:///C:/Users/a%20b/%C3%A7");
        assert_eq!(file_url(Path::new(r"\\server\share\x")), "file://server/share/x");
        assert_eq!(file_url(Path::new(r"\\?\C:\x y")), "file:///C:/x%20y");
        assert_eq!(file_url(Path::new(r"\\?\UNC\server\share")), "file://server/share");
    }
}
