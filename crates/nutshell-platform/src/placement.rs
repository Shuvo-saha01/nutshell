//! Where to put the shortcut popup: the pointer position, the usable area of
//! the monitor under it, and that monitor's scale, all in physical pixels.
//!
//! Queried once when the shortcut fires (no polling). Available where an app
//! may position its own windows: X11 and Windows. On Wayland the compositor
//! places windows, so there is nothing to query and callers let it decide.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }

    pub fn intersect(&self, o: &Rect) -> Option<Rect> {
        let x0 = self.x.max(o.x);
        let y0 = self.y.max(o.y);
        let x1 = (self.x + self.w).min(o.x + o.w);
        let y1 = (self.y + self.h).min(o.y + o.h);
        (x1 > x0 && y1 > y0).then(|| Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 })
    }

    pub fn center(&self) -> (i32, i32) {
        (self.x + self.w / 2, self.y + self.h / 2)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Screen {
    /// Pointer position.
    pub pointer: (i32, i32),
    /// Usable area (minus panels/taskbar) of the monitor under the pointer.
    pub work: Rect,
    /// That monitor's scale factor, if known.
    pub scale: Option<f32>,
}

/// Pointer and monitor information, or None where the app can't place its
/// own windows (Wayland) or the query failed.
pub fn screen() -> Option<Screen> {
    #[cfg(target_os = "linux")]
    return crate::linux::x11::screen();
    #[cfg(windows)]
    return crate::windows::placement::screen();
    #[cfg(not(any(target_os = "linux", windows)))]
    None
}

/// Top-left position for a window of `size` whose point `focus` (relative
/// to the window) should sit at `target`, kept inside `work`.
pub fn place(target: (i32, i32), focus: (i32, i32), size: (i32, i32), work: &Rect) -> (i32, i32) {
    let clamp = |v: i32, lo: i32, len: i32, span: i32| if span >= len { lo } else { v.clamp(lo, lo + len - span) };
    (
        clamp(target.0 - focus.0, work.x, work.w, size.0),
        clamp(target.1 - focus.1, work.y, work.h, size.1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: Rect = Rect { x: 0, y: 32, w: 1920, h: 1048 };

    #[test]
    fn centres_focus_on_target() {
        assert_eq!(place((960, 540), (100, 80), (200, 160), &WORK), (860, 460));
    }

    #[test]
    fn stays_inside_the_work_area_near_corners() {
        // top-left corner: pushed right and below the top panel
        assert_eq!(place((5, 5), (100, 80), (200, 160), &WORK), (0, 32));
        // bottom-right corner
        assert_eq!(place((1919, 1079), (100, 80), (200, 160), &WORK), (1720, 920));
    }

    #[test]
    fn oversized_windows_align_to_the_work_area_origin() {
        assert_eq!(place((960, 540), (1000, 600), (2000, 1200), &WORK), (0, 32));
    }

    #[test]
    fn second_monitor_with_negative_origin() {
        let left = Rect { x: -1280, y: 0, w: 1280, h: 1024 };
        assert_eq!(place((-1270, 10), (50, 50), (100, 100), &left), (-1280, 0));
        assert!(left.contains(-1, 0));
        assert!(!left.contains(0, 0));
    }

    #[test]
    fn rect_intersection() {
        let a = Rect { x: 0, y: 0, w: 100, h: 100 };
        assert_eq!(a.intersect(&Rect { x: 50, y: 50, w: 100, h: 100 }), Some(Rect { x: 50, y: 50, w: 50, h: 50 }));
        assert_eq!(a.intersect(&Rect { x: 100, y: 0, w: 10, h: 10 }), None);
    }
}
