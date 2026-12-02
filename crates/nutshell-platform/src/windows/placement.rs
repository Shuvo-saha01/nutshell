//! Pointer position and the work area / scale of the monitor under it.

use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

use crate::placement::{Rect, Screen};

pub fn screen() -> Option<Screen> {
    // SAFETY: plain Win32 queries with valid out-parameters.
    unsafe {
        let mut pt = POINT::default();
        GetCursorPos(&mut pt).ok()?;
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(mon, &mut info).as_bool() {
            return None;
        }
        let r = info.rcWork;
        let (mut dx, mut dy) = (0u32, 0u32);
        let scale = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).ok().map(|_| dx as f32 / 96.0);
        Some(Screen { pointer: (pt.x, pt.y), work: Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top }, scale })
    }
}
