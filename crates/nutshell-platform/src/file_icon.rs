//! The file manager's icon for a file, loaded at display size (no previews:
//! the type icon only, never the file's contents).

use std::path::{Path, PathBuf};

pub enum FileIcon {
    /// An icon-theme file (SVG or PNG) for the UI toolkit to load.
    Path(PathBuf),
    /// Straight-alpha RGBA pixels.
    Rgba { width: u32, height: u32, pixels: Vec<u8> },
}

/// Icon for `path` (whose MIME type is `mime`) at about `size` physical pixels.
pub fn file_icon(path: &Path, mime: &str, size: u32) -> Option<FileIcon> {
    #[cfg(target_os = "linux")]
    let icon = {
        let _ = path;
        crate::linux::icons::for_mime(mime, size).map(FileIcon::Path)
    };
    #[cfg(windows)]
    let icon = {
        let _ = mime;
        crate::windows::icons::for_path(path, size).map(|(width, height, pixels)| FileIcon::Rgba { width, height, pixels })
    };
    #[cfg(not(any(target_os = "linux", windows)))]
    let icon = {
        let _ = (path, mime, size);
        None
    };
    icon
}

/// Downscale RGBA to at most `size`×`size` (box filter, premultiplied), so
/// large system icons aren't kept around at full resolution.
#[allow(dead_code)]
pub(crate) fn fit(w: u32, h: u32, px: Vec<u8>, size: u32) -> (u32, u32, Vec<u8>) {
    if w <= size && h <= size || w == 0 || h == 0 {
        return (w, h, px);
    }
    let f = (w.max(h) as f32 / size as f32).ceil() as u32;
    let (nw, nh) = (w.div_ceil(f), h.div_ceil(f));
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    for y in 0..nh {
        for x in 0..nw {
            let (mut r, mut g, mut b, mut a, mut n) = (0u32, 0u32, 0u32, 0u32, 0u32);
            for sy in y * f..((y + 1) * f).min(h) {
                for sx in x * f..((x + 1) * f).min(w) {
                    let i = ((sy * w + sx) * 4) as usize;
                    let pa = px[i + 3] as u32;
                    r += px[i] as u32 * pa;
                    g += px[i + 1] as u32 * pa;
                    b += px[i + 2] as u32 * pa;
                    a += pa;
                    n += 1;
                }
            }
            let o = ((y * nw + x) * 4) as usize;
            if let (Some(r), Some(g), Some(b)) = (r.checked_div(a), g.checked_div(a), b.checked_div(a)) {
                out[o] = r as u8;
                out[o + 1] = g as u8;
                out[o + 2] = b as u8;
            }
            out[o + 3] = (a / n.max(1)) as u8;
        }
    }
    (nw, nh, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_downscales_and_keeps_small_icons() {
        let px = vec![255u8; 256 * 256 * 4];
        let (w, h, out) = fit(256, 256, px, 96);
        assert_eq!((w, h), (86, 86)); // factor 3
        assert_eq!(out.len(), (86 * 86 * 4) as usize);
        assert_eq!(&out[..4], &[255, 255, 255, 255]);
        let (w, h, _) = fit(48, 48, vec![0; 48 * 48 * 4], 96);
        assert_eq!((w, h), (48, 48));
    }

    #[test]
    fn fit_ignores_colour_of_transparent_pixels() {
        // one opaque red pixel, three transparent white ones
        let px = vec![255, 0, 0, 255, 255, 255, 255, 0, 255, 255, 255, 0, 255, 255, 255, 0];
        let (_, _, out) = fit(2, 2, px, 1);
        assert_eq!(&out[..3], &[255, 0, 0]);
        assert_eq!(out[3], 63);
    }
}
