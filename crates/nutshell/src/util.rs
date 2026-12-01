//! Formatting helpers for display text.

use std::path::Path;

pub fn format_bytes(n: u64) -> String {
    if n < 1024 {
        return format!("{n} B");
    }
    let units = ["KB", "MB", "GB", "TB"];
    let mut v = n as f64 / 1024.0;
    let mut i = 0;
    while v >= 1024.0 && i < units.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if v >= 100.0 {
        format!("{:.0} {}", v, units[i])
    } else {
        let s = format!("{v:.1}");
        format!("{} {}", s.strip_suffix(".0").unwrap_or(&s), units[i])
    }
}

/// Replace the home directory with `~` for display.
pub fn tildify(p: &Path) -> String {
    if let Some(home) = dirs::home_dir() {
        if let Ok(rest) = p.strip_prefix(&home) {
            return if rest.as_os_str().is_empty() {
                "~".into()
            } else {
                format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display())
            };
        }
    }
    p.display().to_string()
}

pub fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string())
}

/// Keep both ends of long names visible: "quarterly-rep…final.pdf".
pub fn middle_truncate(s: &str, max: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max {
        return s.to_string();
    }
    let ext_len = s.rfind('.').map(|i| s[i..].chars().count()).filter(|&n| n <= 8).unwrap_or(0);
    let keep = max.saturating_sub(ext_len + 1);
    let head = (keep * 3).div_ceil(5);
    let tail = keep - head;
    let stem_len = chars.len() - ext_len;
    let mut out: String = chars[..head].iter().collect();
    out.push('…');
    out.extend(&chars[stem_len - tail..]);
    out
}

pub fn relative_time(t: chrono::DateTime<chrono::Local>, now: chrono::DateTime<chrono::Local>) -> String {
    let s = (now - t).num_seconds();
    if s < 45 {
        return "just now".into();
    }
    let m = (s + 30) / 60;
    if m < 60 {
        return format!("{m} min ago");
    }
    if t.date_naive() == now.date_naive() {
        return t.format("%H:%M").to_string();
    }
    if (now.date_naive() - t.date_naive()).num_days() == 1 {
        return format!("Yesterday {}", t.format("%H:%M"));
    }
    if (now - t).num_days() < 7 {
        return t.format("%a %H:%M").to_string();
    }
    t.format("%-d %b %Y").to_string()
}

/// "1 file" / "3 files"
pub fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(1023), "1023 B");
        assert_eq!(format_bytes(1024), "1 KB");
        assert_eq!(format_bytes(1536), "1.5 KB");
        assert_eq!(format_bytes(2_500_000), "2.4 MB");
        assert_eq!(format_bytes(150 * 1024 * 1024), "150 MB");
    }

    #[test]
    fn truncation_keeps_extension() {
        let s = middle_truncate("quarterly-report-for-the-board-final-version.pdf", 30);
        assert!(s.ends_with("version.pdf") || s.ends_with(".pdf"), "{s}");
        assert!(s.contains('…'));
        assert_eq!(s.chars().count(), 30);
        assert_eq!(middle_truncate("short.pdf", 30), "short.pdf");
    }

    #[test]
    fn relative() {
        use chrono::{Duration, Local};
        let now = Local::now();
        assert_eq!(relative_time(now - Duration::seconds(10), now), "just now");
        assert_eq!(relative_time(now - Duration::minutes(5), now), "5 min ago");
    }
}
