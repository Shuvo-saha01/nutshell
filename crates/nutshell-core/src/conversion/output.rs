//! Output file naming and safe placement.
//!
//! Guarantees:
//! * the source file is never overwritten;
//! * an existing file is never overwritten unless the caller explicitly chose
//!   [`Collision::Overwrite`];
//! * a final path is *reserved* with `O_CREAT|O_EXCL` (`CREATE_NEW` on
//!   Windows) before the converted file
//!   is moved into place, so two concurrent conversions can't pick the same name;
//! * output appears atomically (rename), never half-written.

use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::error::ConvertError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Collision {
    /// Add a " (1)", " (2)" … suffix.
    #[default]
    KeepBoth,
    /// Replace an existing output file (never the source).
    Overwrite,
}

/// Remove characters that are invalid or awkward in file names on common
/// file systems, keeping Unicode letters intact.
pub fn sanitize_stem(stem: &str) -> String {
    let cleaned: String = stem
        .chars()
        .map(|c| match c {
            '/' | '\\' | '\0' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_start_matches('.').trim();
    if trimmed.is_empty() {
        "converted".to_string()
    } else {
        // keep names well below NAME_MAX (255 bytes) to leave room for suffixes
        let mut out = String::new();
        for c in trimmed.chars() {
            if out.len() + c.len_utf8() > 200 {
                break;
            }
            out.push(c);
        }
        out
    }
}

pub fn candidate(dir: &Path, stem: &str, ext: &str, n: u32) -> PathBuf {
    let name = if n == 0 {
        format!("{stem}{}", dot(ext))
    } else {
        format!("{stem} ({n}){}", dot(ext))
    };
    dir.join(name)
}

fn dot(ext: &str) -> String {
    if ext.is_empty() {
        String::new()
    } else {
        format!(".{ext}")
    }
}

/// Reserve a unique file path in `dir` by atomically creating an empty file.
pub fn reserve_file(dir: &Path, stem: &str, ext: &str) -> Result<PathBuf, ConvertError> {
    for n in 0..10_000 {
        let p = candidate(dir, stem, ext, n);
        match OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(_) => return Ok(p),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                return Err(ConvertError::NotWritable(dir.display().to_string()))
            }
            Err(e) => return Err(e.into()),
        }
    }
    Err(ConvertError::Io("could not find a free file name".into()))
}

/// Reserve a unique directory in `dir`.
pub fn reserve_dir(dir: &Path, name: &str) -> Result<PathBuf, ConvertError> {
    for n in 0..10_000 {
        let p = candidate(dir, name, "", n);
        match fs::create_dir(&p) {
            Ok(()) => return Ok(p),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                return Err(ConvertError::NotWritable(dir.display().to_string()))
            }
            Err(e) => return Err(e.into()),
        }
    }
    Err(ConvertError::Io("could not find a free folder name".into()))
}

/// OS error code for "rename across file systems/volumes".
#[cfg(unix)]
const CROSS_DEVICE: i32 = libc::EXDEV;
/// ERROR_NOT_SAME_DEVICE: `MoveFileExW` without `MOVEFILE_COPY_ALLOWED`
/// (what `fs::rename` uses) can't move between volumes.
#[cfg(windows)]
const CROSS_DEVICE: i32 = 17;

/// Move `src` to `dst`, falling back to copy + rename when they are on
/// different file systems.
pub fn move_file(src: &Path, dst: &Path) -> Result<(), ConvertError> {
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(e) if e.raw_os_error() == Some(CROSS_DEVICE) => {
            let parent = dst.parent().unwrap_or(Path::new("."));
            let tmp = parent.join(format!(
                ".{}.nutshell-partial",
                dst.file_name().and_then(|n| n.to_str()).unwrap_or("output")
            ));
            let res = fs::copy(src, &tmp).and_then(|_| fs::rename(&tmp, dst));
            if res.is_err() {
                let _ = fs::remove_file(&tmp);
            }
            res.map_err(ConvertError::from)?;
            let _ = fs::remove_file(src);
            Ok(())
        }
        Err(e) => Err(e.into()),
    }
}

/// Decide where a single output goes and move it there.
pub fn place(
    produced: &Path,
    dir: &Path,
    stem: &str,
    ext: &str,
    collision: Collision,
    source: &Path,
) -> Result<PathBuf, ConvertError> {
    let stem = sanitize_stem(stem);
    let direct = candidate(dir, &stem, ext, 0);
    let is_source = same_file(&direct, source);
    let target = if collision == Collision::Overwrite && !is_source && !direct.is_dir() {
        direct
    } else {
        reserve_file(dir, &stem, ext)?
    };
    if let Err(e) = move_file(produced, &target) {
        // Don't leave our empty reservation behind.
        if fs::metadata(&target).map(|m| m.len() == 0).unwrap_or(false) {
            let _ = fs::remove_file(&target);
        }
        return Err(e);
    }
    Ok(target)
}

pub fn same_file(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// Paths that would be overwritten with [`Collision::Overwrite`].
pub fn existing_target(dir: &Path, stem: &str, ext: &str) -> Option<PathBuf> {
    let p = candidate(dir, &sanitize_stem(stem), ext, 0);
    p.exists().then_some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_names_get_numbered() {
        let d = tempfile::tempdir().unwrap();
        let a = reserve_file(d.path(), "report", "pdf").unwrap();
        let b = reserve_file(d.path(), "report", "pdf").unwrap();
        let c = reserve_file(d.path(), "report", "pdf").unwrap();
        assert_eq!(a.file_name().unwrap(), "report.pdf");
        assert_eq!(b.file_name().unwrap(), "report (1).pdf");
        assert_eq!(c.file_name().unwrap(), "report (2).pdf");
    }

    #[test]
    fn keep_both_never_overwrites_existing() {
        let d = tempfile::tempdir().unwrap();
        let existing = d.path().join("photo.png");
        fs::write(&existing, b"original").unwrap();
        let produced = d.path().join("tmp-out");
        fs::write(&produced, b"new").unwrap();
        let out = place(&produced, d.path(), "photo", "png", Collision::KeepBoth, Path::new("/nonexistent")).unwrap();
        assert_eq!(out.file_name().unwrap(), "photo (1).png");
        assert_eq!(fs::read(&existing).unwrap(), b"original");
        assert_eq!(fs::read(&out).unwrap(), b"new");
    }

    #[test]
    fn overwrite_replaces_other_files_but_never_the_source() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("data.csv");
        fs::write(&src, b"source").unwrap();
        let produced = d.path().join("tmp1");
        fs::write(&produced, b"converted").unwrap();
        // Writing data.csv → data.csv would clobber the source: must be renamed.
        let out = place(&produced, d.path(), "data", "csv", Collision::Overwrite, &src).unwrap();
        assert_eq!(out.file_name().unwrap(), "data (1).csv");
        assert_eq!(fs::read(&src).unwrap(), b"source");

        let other = d.path().join("data.xlsx");
        fs::write(&other, b"old").unwrap();
        let produced2 = d.path().join("tmp2");
        fs::write(&produced2, b"fresh").unwrap();
        let out2 = place(&produced2, d.path(), "data", "xlsx", Collision::Overwrite, &src).unwrap();
        assert_eq!(out2, other);
        assert_eq!(fs::read(&other).unwrap(), b"fresh");
    }

    #[test]
    fn sanitizes_hostile_names() {
        assert_eq!(sanitize_stem("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(sanitize_stem("  ...  "), "converted");
        assert_eq!(sanitize_stem("résumé: final?"), "résumé_ final_");
        assert_eq!(sanitize_stem("a\nb"), "a_b");
        let long = "x".repeat(400);
        assert!(sanitize_stem(&long).len() <= 200);
    }

    #[test]
    fn unicode_and_spaces_survive() {
        let d = tempfile::tempdir().unwrap();
        let p = reserve_file(d.path(), "Отчёт 2024 — final", "pdf").unwrap();
        assert_eq!(p.file_name().unwrap().to_str().unwrap(), "Отчёт 2024 — final.pdf");
    }

    #[cfg(unix)]
    #[test]
    fn unwritable_dir_reports_clearly() {
        if unsafe { libc::geteuid() } == 0 {
            return; // root ignores permissions
        }
        let d = tempfile::tempdir().unwrap();
        let ro = d.path().join("ro");
        fs::create_dir(&ro).unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&ro, fs::Permissions::from_mode(0o555)).unwrap();
        let err = reserve_file(&ro, "x", "pdf").unwrap_err();
        assert!(matches!(err, ConvertError::NotWritable(_)));
        fs::set_permissions(&ro, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn reserved_dirs_are_unique() {
        let d = tempfile::tempdir().unwrap();
        let a = reserve_dir(d.path(), "slides-png").unwrap();
        let b = reserve_dir(d.path(), "slides-png").unwrap();
        assert_ne!(a, b);
        assert!(a.is_dir() && b.is_dir());
    }
}
