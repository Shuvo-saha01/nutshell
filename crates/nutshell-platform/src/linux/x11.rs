//! Pointer position and monitor work area on X11, for placing the popup.
//!
//! Uses x11-dl (already linked through winit), which loads libX11/libXrandr
//! at runtime: one short-lived connection per shortcut press, no polling.
//! Returns None on Wayland, where the compositor places windows.

use std::ffi::CStr;
use std::os::raw::{c_int, c_uchar, c_uint, c_ulong};
use std::ptr;

use x11_dl::xlib::{self, Xlib};
use x11_dl::xrandr::Xrandr;

use crate::placement::{Rect, Screen};

/// True when winit will open its windows through X11 (also under XWayland
/// when forced with WINIT_UNIX_BACKEND=x11 or without WAYLAND_DISPLAY).
fn uses_x11() -> bool {
    if std::env::var_os("DISPLAY").is_none() {
        return false;
    }
    let forced = std::env::var("WINIT_UNIX_BACKEND").map(|v| v == "x11").unwrap_or(false);
    forced || std::env::var_os("WAYLAND_DISPLAY").is_none()
}

pub fn screen() -> Option<Screen> {
    if !uses_x11() {
        return None;
    }
    let xlib = Xlib::open().ok()?;
    // SAFETY: plain Xlib calls on a display we open and close here; every
    // returned buffer is freed with XFree / XRRFreeMonitors.
    unsafe {
        let dpy = (xlib.XOpenDisplay)(ptr::null());
        if dpy.is_null() {
            return None;
        }
        let out = query(&xlib, dpy);
        (xlib.XCloseDisplay)(dpy);
        out
    }
}

unsafe fn query(xlib: &Xlib, dpy: *mut xlib::Display) -> Option<Screen> {
    let root = (xlib.XDefaultRootWindow)(dpy);
    let (mut r, mut c): (c_ulong, c_ulong) = (0, 0);
    let (mut px, mut py, mut wx, mut wy): (c_int, c_int, c_int, c_int) = (0, 0, 0, 0);
    let mut mask: c_uint = 0;
    if (xlib.XQueryPointer)(dpy, root, &mut r, &mut c, &mut px, &mut py, &mut wx, &mut wy, &mut mask) == 0 {
        return None;
    }
    let scr = (xlib.XDefaultScreen)(dpy);
    let whole = Rect { x: 0, y: 0, w: (xlib.XDisplayWidth)(dpy, scr), h: (xlib.XDisplayHeight)(dpy, scr) };
    let monitor = monitor_at(dpy, root, px, py).unwrap_or(whole);
    // _NET_WORKAREA spans all monitors; intersecting keeps panels out on
    // the common layouts (panels at the outer edges of the screen).
    let work = net_workarea(xlib, dpy, root).and_then(|w| w.intersect(&monitor)).unwrap_or(monitor);
    Some(Screen { pointer: (px, py), work, scale: xft_scale(xlib, dpy) })
}

unsafe fn monitor_at(dpy: *mut xlib::Display, root: c_ulong, x: i32, y: i32) -> Option<Rect> {
    let xrandr = Xrandr::open().ok()?;
    let mut n: c_int = 0;
    let list = (xrandr.XRRGetMonitors)(dpy, root, 1, &mut n);
    if list.is_null() {
        return None;
    }
    let mons = std::slice::from_raw_parts(list, n.max(0) as usize);
    let found = mons
        .iter()
        .map(|m| Rect { x: m.x, y: m.y, w: m.width, h: m.height })
        .find(|r| r.contains(x, y));
    (xrandr.XRRFreeMonitors)(list);
    found
}

unsafe fn net_workarea(xlib: &Xlib, dpy: *mut xlib::Display, root: c_ulong) -> Option<Rect> {
    let atom = (xlib.XInternAtom)(dpy, c"_NET_WORKAREA".as_ptr(), 1);
    if atom == 0 {
        return None;
    }
    let mut actual_type: c_ulong = 0;
    let mut format: c_int = 0;
    let (mut n, mut after): (c_ulong, c_ulong) = (0, 0);
    let mut data: *mut c_uchar = ptr::null_mut();
    let ok = (xlib.XGetWindowProperty)(dpy, root, atom, 0, 4, 0, xlib::XA_CARDINAL, &mut actual_type, &mut format, &mut n, &mut after, &mut data);
    if ok != 0 || data.is_null() {
        return None;
    }
    // Format-32 properties are returned as C longs.
    let v = std::slice::from_raw_parts(data as *const std::os::raw::c_long, n as usize);
    let out = (format == 32 && n >= 4).then(|| Rect { x: v[0] as i32, y: v[1] as i32, w: v[2] as i32, h: v[3] as i32 });
    (xlib.XFree)(data as *mut _);
    out.filter(|r| r.w > 0 && r.h > 0)
}

/// The scale winit uses on X11: WINIT_X11_SCALE_FACTOR, else Xft.dpi / 96.
unsafe fn xft_scale(xlib: &Xlib, dpy: *mut xlib::Display) -> Option<f32> {
    if let Some(f) = std::env::var("WINIT_X11_SCALE_FACTOR").ok().and_then(|v| v.parse::<f32>().ok()) {
        return Some(f);
    }
    let s = (xlib.XResourceManagerString)(dpy);
    if s.is_null() {
        return None;
    }
    parse_xft_dpi(&CStr::from_ptr(s).to_string_lossy()).map(|dpi| dpi / 96.0)
}

fn parse_xft_dpi(resources: &str) -> Option<f32> {
    resources.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        (k.trim() == "Xft.dpi").then(|| v.trim().parse::<f32>().ok()).flatten().filter(|d| *d > 0.0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_xft_dpi() {
        assert_eq!(parse_xft_dpi("Xft.antialias:\t1\nXft.dpi:\t192\n"), Some(192.0));
        assert_eq!(parse_xft_dpi("Xft.dpi: 96"), Some(96.0));
        assert_eq!(parse_xft_dpi("Xcursor.size: 24"), None);
        assert_eq!(parse_xft_dpi("Xft.dpi: nope"), None);
    }
}
