//! The file manager's icon for a file type, from the user's icon theme.
//!
//! gio maps the MIME type to themed icon names; this module resolves those
//! names through the freedesktop icon-theme lookup (theme → inherited
//! themes → hicolor), picking the file closest to the display size. Only
//! index.theme files are read; nothing is cached between calls.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use gio::prelude::*;

/// Icon file for `mime` at roughly `size` physical pixels.
pub fn for_mime(mime: &str, size: u32) -> Option<PathBuf> {
    let names = icon_names(mime);
    if names.is_empty() {
        return None;
    }
    let theme = current_theme();
    lookup(&base_dirs(), theme.as_deref().unwrap_or("hicolor"), &names, size)
}

fn icon_names(mime: &str) -> Vec<String> {
    let ct = gio::content_type_from_mime_type(mime).map(|s| s.to_string()).unwrap_or_else(|| mime.to_string());
    let mut names: Vec<String> = vec![];
    if let Ok(themed) = gio::content_type_get_icon(&ct).downcast::<gio::ThemedIcon>() {
        names.extend(themed.names().iter().map(|n| n.to_string()));
    }
    if let Some(generic) = gio::content_type_get_generic_icon_name(&ct) {
        names.push(generic.to_string());
    }
    names.push("text-x-generic".into());
    names.retain(|n| !n.ends_with("-symbolic"));
    let mut seen = std::collections::HashSet::new();
    names.retain(|n| seen.insert(n.clone()));
    names
}

fn current_theme() -> Option<String> {
    let schema = "org.gnome.desktop.interface";
    // Settings::new aborts on a missing schema, so check first.
    gio::SettingsSchemaSource::default()?.lookup(schema, true)?;
    let t = gio::Settings::new(schema).string("icon-theme").to_string();
    (!t.is_empty()).then_some(t)
}

fn base_dirs() -> Vec<PathBuf> {
    let mut v = vec![];
    if let Some(d) = dirs::data_dir() {
        v.push(d.join("icons"));
    }
    if let Some(h) = dirs::home_dir() {
        v.push(h.join(".icons"));
    }
    let data_dirs = std::env::var("XDG_DATA_DIRS").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    v.extend(data_dirs.split(':').filter(|s| !s.is_empty()).map(|d| Path::new(d).join("icons")));
    v
}

#[derive(Debug)]
struct Dir {
    path: String,
    size: u32,
    scale: u32,
    min: u32,
    max: u32,
    threshold: u32,
    kind: Kind,
}

#[derive(Debug, PartialEq)]
enum Kind {
    Fixed,
    Scalable,
    Threshold,
}

impl Dir {
    /// freedesktop "DirectorySizeDistance", in physical pixels.
    fn distance(&self, size: u32) -> u32 {
        let (s, scale) = (size as i64, self.scale.max(1) as i64);
        let d = match self.kind {
            Kind::Fixed => (self.size as i64 * scale - s).abs(),
            Kind::Scalable => {
                if s < self.min as i64 * scale {
                    self.min as i64 * scale - s
                } else if s > self.max as i64 * scale {
                    s - self.max as i64 * scale
                } else {
                    0
                }
            }
            Kind::Threshold => {
                let (lo, hi) = ((self.size as i64 - self.threshold as i64) * scale, (self.size as i64 + self.threshold as i64) * scale);
                if s < lo {
                    lo - s
                } else if s > hi {
                    s - hi
                } else {
                    0
                }
            }
        };
        d as u32
    }
}

struct Theme {
    roots: Vec<PathBuf>,
    inherits: Vec<String>,
    dirs: Vec<Dir>,
}

fn parse_index(text: &str) -> (Vec<String>, Vec<Dir>) {
    let mut sections: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut cur = String::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') && line.ends_with(']') {
            cur = line[1..line.len() - 1].to_string();
        } else if let Some((k, v)) = line.split_once('=') {
            sections.entry(cur.clone()).or_default().insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    let head = sections.get("Icon Theme").cloned().unwrap_or_default();
    let list = |k: &str| head.get(k).map(|v| v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect::<Vec<_>>()).unwrap_or_default();
    let inherits = list("Inherits");
    let mut dirs = vec![];
    for name in list("Directories").into_iter().chain(list("ScaledDirectories")) {
        let Some(s) = sections.get(&name) else { continue };
        let context = s.get("Context").map(String::as_str).unwrap_or("");
        if context != "MimeTypes" && !name.contains("mimetypes") {
            continue;
        }
        if name.contains("symbolic") {
            continue;
        }
        let num = |k: &str| s.get(k).and_then(|v| v.parse::<u32>().ok());
        let Some(size) = num("Size") else { continue };
        let kind = match s.get("Type").map(String::as_str) {
            Some("Fixed") => Kind::Fixed,
            Some("Scalable") => Kind::Scalable,
            _ => Kind::Threshold,
        };
        dirs.push(Dir {
            path: name,
            size,
            scale: num("Scale").unwrap_or(1),
            min: num("MinSize").unwrap_or(size),
            max: num("MaxSize").unwrap_or(size),
            threshold: num("Threshold").unwrap_or(2),
            kind,
        });
    }
    (inherits, dirs)
}

fn load_theme(bases: &[PathBuf], name: &str) -> Option<Theme> {
    let roots: Vec<PathBuf> = bases.iter().map(|b| b.join(name)).filter(|p| p.is_dir()).collect();
    let index = roots.iter().find_map(|r| std::fs::read_to_string(r.join("index.theme")).ok())?;
    let (inherits, dirs) = parse_index(&index);
    Some(Theme { roots, inherits, dirs })
}

fn find_in(theme: &Theme, names: &[String], size: u32) -> Option<PathBuf> {
    for name in names {
        // SVGs rank by the spec's directory distance. Bitmaps rank by how
        // far their pixel size is from the display size (smaller ones count
        // double: upscaling blurs), so a "scalable" 512px PNG isn't decoded
        // to be shown at 96px when a 96px one exists.
        let mut best: Option<(u32, PathBuf)> = None;
        for dir in &theme.dirs {
            let d = dir.distance(size);
            for root in &theme.roots {
                for ext in ["svg", "png"] {
                    let px = dir.size * dir.scale.max(1);
                    let key = if ext == "svg" { d } else if px >= size { px - size } else { (size - px) * 2 };
                    if best.as_ref().is_some_and(|(bk, _)| *bk <= key) {
                        continue;
                    }
                    let p = root.join(&dir.path).join(format!("{name}.{ext}"));
                    if p.is_file() {
                        best = Some((key, p));
                    }
                }
            }
        }
        if let Some((_, p)) = best {
            return Some(p);
        }
    }
    None
}

/// Look `names` up in `theme`, then what it inherits, then hicolor.
fn lookup(bases: &[PathBuf], theme: &str, names: &[String], size: u32) -> Option<PathBuf> {
    let mut queue = vec![theme.to_string()];
    let mut visited = std::collections::HashSet::new();
    while !queue.is_empty() {
        let name = queue.remove(0);
        if !visited.insert(name.clone()) {
            continue;
        }
        if let Some(t) = load_theme(bases, &name) {
            if let Some(p) = find_in(&t, names, size) {
                return Some(p);
            }
            queue.extend(t.inherits.iter().cloned());
        }
        if queue.is_empty() && !visited.contains("hicolor") {
            queue.push("hicolor".into());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(p: &Path) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, b"x").unwrap();
    }

    #[test]
    fn resolves_through_inheritance_and_prefers_the_closest_size() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().to_path_buf();
        std::fs::create_dir_all(base.join("Child")).unwrap();
        std::fs::write(base.join("Child/index.theme"), "[Icon Theme]\nName=Child\nInherits=Parent\nDirectories=16x16/apps\n[16x16/apps]\nSize=16\nContext=Applications\n").unwrap();
        std::fs::create_dir_all(base.join("Parent")).unwrap();
        std::fs::write(
            base.join("Parent/index.theme"),
            "[Icon Theme]\nName=Parent\nDirectories=16x16/mimetypes,48x48/mimetypes,scalable/mimetypes,symbolic/mimetypes\n\
             [16x16/mimetypes]\nSize=16\nContext=MimeTypes\nType=Fixed\n\
             [48x48/mimetypes]\nSize=48\nContext=MimeTypes\nType=Fixed\n\
             [scalable/mimetypes]\nSize=128\nMinSize=8\nMaxSize=512\nContext=MimeTypes\nType=Scalable\n\
             [symbolic/mimetypes]\nSize=16\nMinSize=8\nMaxSize=512\nContext=MimeTypes\nType=Scalable\n",
        )
        .unwrap();
        touch(&base.join("Parent/16x16/mimetypes/application-pdf.png"));
        touch(&base.join("Parent/48x48/mimetypes/application-pdf.png"));
        touch(&base.join("Parent/scalable/mimetypes/image-x-generic.svg"));
        let bases = vec![base.clone()];
        let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();

        assert_eq!(lookup(&bases, "Child", &names(&["application-pdf"]), 48), Some(base.join("Parent/48x48/mimetypes/application-pdf.png")));
        assert_eq!(lookup(&bases, "Child", &names(&["application-pdf"]), 20), Some(base.join("Parent/16x16/mimetypes/application-pdf.png")));
        // first name missing → next name; scalable fits any size
        assert_eq!(
            lookup(&bases, "Child", &names(&["image-png", "image-x-generic"]), 96),
            Some(base.join("Parent/scalable/mimetypes/image-x-generic.svg"))
        );
        assert_eq!(lookup(&bases, "Missing", &names(&["application-pdf"]), 48), None);
    }

    #[test]
    fn prefers_bitmaps_at_display_size_over_large_scalable_pngs() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().to_path_buf();
        std::fs::create_dir_all(base.join("T")).unwrap();
        std::fs::write(
            base.join("T/index.theme"),
            "[Icon Theme]\nName=T\nDirectories=512x512/mimetypes,48x48/mimetypes\nScaledDirectories=48x48@2x/mimetypes\n\
             [512x512/mimetypes]\nSize=512\nMinSize=64\nMaxSize=512\nContext=MimeTypes\nType=Scalable\n\
             [48x48/mimetypes]\nSize=48\nContext=MimeTypes\nType=Fixed\n\
             [48x48@2x/mimetypes]\nSize=48\nScale=2\nContext=MimeTypes\nType=Fixed\n",
        )
        .unwrap();
        for d in ["512x512", "48x48", "48x48@2x"] {
            touch(&base.join(format!("T/{d}/mimetypes/video-mp4.png")));
        }
        let n = vec!["video-mp4".to_string()];
        assert_eq!(lookup(std::slice::from_ref(&base), "T", &n, 96), Some(base.join("T/48x48@2x/mimetypes/video-mp4.png")));
        assert_eq!(lookup(std::slice::from_ref(&base), "T", &n, 48), Some(base.join("T/48x48/mimetypes/video-mp4.png")));
        assert_eq!(lookup(std::slice::from_ref(&base), "T", &n, 72), Some(base.join("T/48x48@2x/mimetypes/video-mp4.png")));
    }

    #[test]
    fn real_theme_lookup_does_not_panic() {
        // Whatever is installed here, this must return promptly.
        let _ = for_mime("application/pdf", 48);
        let _ = for_mime("not/a-type", 48);
    }
}
