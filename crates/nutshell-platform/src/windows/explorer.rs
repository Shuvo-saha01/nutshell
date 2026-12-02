//! Files selected in File Explorer (or on the desktop), read through the
//! Shell automation API:
//!
//! `IShellWindows` lists every Explorer window (one entry per tab on
//! Windows 11) → each entry's `IShellBrowser` → its active `IShellView` as
//! an `IFolderView` → the selected items and the current folder.

use std::path::PathBuf;
use std::time::Duration;

use windows::core::{w, Interface, PWSTR};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, IDispatch, CLSCTX_LOCAL_SERVER};
use windows::Win32::System::Variant::{VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_I4};
use windows::Win32::UI::Shell::{
    IFolderView, IFolderView2, IPersistFolder2, IShellBrowser, IShellItemArray, IShellWindows, IUnknown_QueryService,
    IWebBrowserApp, SHGetNameFromIDList, ShellWindows, CSIDL_DESKTOP, SID_STopLevelBrowser, SIGDN_FILESYSPATH,
    SVGIO_SELECTION, SWC_DESKTOP, SWFO_NEEDDISPATCH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetClassNameW, GetForegroundWindow, GetTopWindow, GetWindow, GW_HWNDNEXT,
};

use crate::placement::Rect;
use crate::selection::{Selection, SelectionProvider};

pub struct Explorer;

impl SelectionProvider for Explorer {
    fn name(&self) -> &'static str {
        "File Explorer"
    }

    /// Safe from any thread: the COM work runs on its own STA thread. If
    /// Explorer hangs, we give up after a few seconds rather than block.
    fn selection(&self) -> Option<Selection> {
        super::shell::in_com_thread(current_selection).recv_timeout(Duration::from_secs(3)).ok().flatten()
    }
}

fn variant_i32(v: i32) -> VARIANT {
    VARIANT {
        Anonymous: VARIANT_0 {
            Anonymous: std::mem::ManuallyDrop::new(VARIANT_0_0 {
                vt: VT_I4,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: VARIANT_0_0_0 { lVal: v },
            }),
        },
    }
}

fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 64];
    // SAFETY: the buffer length is passed via the slice.
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// The desktop is drawn by a "Progman" or "WorkerW" window.
fn is_desktop(hwnd: HWND) -> bool {
    matches!(class_name(hwnd).as_str(), "Progman" | "WorkerW")
}

/// Takes ownership of a shell-allocated string.
fn take_pwstr(p: PWSTR) -> Option<String> {
    // SAFETY: `p` came from a shell API that allocates with CoTaskMemAlloc;
    // we read it once and free it.
    unsafe {
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

/// Screen rectangle of the single selected item on the desktop. The desktop
/// is a classic list view, where item positions are stable and meaningful;
/// Explorer windows (details/tiles, scrolled, virtualised) are not trusted.
fn desktop_anchor(browser: &IShellBrowser, view: &IFolderView) -> Option<Rect> {
    // SAFETY: COM/user32 calls on live interfaces and windows; the item
    // ID list we get is freed.
    unsafe {
        if view.ItemCount(SVGIO_SELECTION).ok()? != 1 {
            return None;
        }
        let index = view.cast::<IFolderView2>().ok()?.GetSelectedItem(-1).ok()?;
        let pidl = view.Item(index).ok()?;
        let pos = view.GetItemPosition(pidl);
        CoTaskMemFree(Some(pidl as *const _));
        let mut pt = pos.ok()?;
        let mut cell = POINT::default();
        view.GetSpacing(&mut cell).ok()?;
        let defview = browser.QueryActiveShellView().ok()?.GetWindow().ok()?;
        let list = FindWindowExW(Some(defview), None, w!("SysListView32"), None).ok()?;
        if !ClientToScreen(list, &mut pt).as_bool() || cell.x <= 0 || cell.y <= 0 {
            return None;
        }
        Some(Rect { x: pt.x, y: pt.y, w: cell.x, h: cell.y })
    }
}

/// Selection and folder of one Explorer view.
fn read_view(browser: &IShellBrowser, focused: bool, desktop: bool) -> Option<Selection> {
    // SAFETY: COM calls on live interfaces; returned memory is freed.
    unsafe {
        let view: IFolderView = browser.QueryActiveShellView().ok()?.cast().ok()?;
        let folder = view.GetFolder::<IPersistFolder2>().ok().and_then(|f| {
            let pidl = f.GetCurFolder().ok()?;
            let name = SHGetNameFromIDList(pidl, SIGDN_FILESYSPATH).ok().and_then(take_pwstr);
            CoTaskMemFree(Some(pidl as *const _));
            name.map(PathBuf::from)
        });
        let mut files = vec![];
        // Fails when nothing is selected.
        if let Ok(items) = view.Items::<IShellItemArray>(SVGIO_SELECTION) {
            for i in 0..items.GetCount().unwrap_or(0) {
                // Virtual items (Control Panel, phones, …) have no file-system path.
                let path = items.GetItemAt(i).and_then(|item| item.GetDisplayName(SIGDN_FILESYSPATH));
                if let Some(p) = path.ok().and_then(take_pwstr).map(PathBuf::from) {
                    // Like the Nautilus bridge: files only, not folders.
                    if p.is_absolute() && p.is_file() {
                        files.push(p);
                    }
                }
            }
        }
        let anchor = if desktop && files.len() == 1 { desktop_anchor(browser, &view) } else { None };
        // Explorer reports no change time; the selection is as of now.
        Some(Selection { source: "File Explorer", files, folder: folder.filter(|f| f.is_dir()), focused, age_secs: 0.0, anchor })
    }
}

/// The browser behind the desktop (its icons are a shell view too).
fn desktop_browser(windows: &IShellWindows) -> Option<IShellBrowser> {
    let mut hwnd = 0i32;
    // SAFETY: COM calls with valid in/out parameters.
    unsafe {
        let disp: IDispatch = windows
            .FindWindowSW(&variant_i32(CSIDL_DESKTOP as i32), &VARIANT::default(), SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH)
            .ok()?;
        IUnknown_QueryService(&disp, &SID_STopLevelBrowser).ok()
    }
}

/// Top-level windows in z-order, front first.
fn z_order() -> Vec<HWND> {
    let mut out = vec![];
    // SAFETY: plain window enumeration; stops at the end of the list.
    let mut next = unsafe { GetTopWindow(None) }.ok();
    while let Some(h) = next.filter(|h| !h.is_invalid()) {
        out.push(h);
        next = unsafe { GetWindow(h, GW_HWNDNEXT) }.ok();
    }
    out
}

/// The focused Explorer window's selection; otherwise the frontmost
/// Explorer window's, marked as not focused.
fn current_selection() -> Option<Selection> {
    // SAFETY: COM calls on interfaces we own; the apartment was set up by
    // in_com_thread.
    unsafe {
        let foreground = GetForegroundWindow();
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER).ok()?;
        if is_desktop(foreground) {
            return read_view(&desktop_browser(&windows)?, true, true);
        }

        // (top-level window, browser of its visible tab)
        let mut candidates: Vec<(HWND, IShellBrowser)> = vec![];
        for i in 0..windows.Count().unwrap_or(0) {
            let Ok(app) = windows.Item(&variant_i32(i)).and_then(|d| d.cast::<IWebBrowserApp>()) else { continue };
            let Ok(top) = app.HWND() else { continue };
            let top = HWND(top.0 as *mut _);
            let Ok(browser) = IUnknown_QueryService::<_, IShellBrowser>(&app, &SID_STopLevelBrowser) else { continue };
            // With tabs, all of a window's tabs share its HWND; the visible
            // one is the first "ShellTabWindowClass" child.
            if let Ok(active_tab) = FindWindowExW(Some(top), None, w!("ShellTabWindowClass"), None) {
                if browser.GetWindow().ok() != Some(active_tab) {
                    continue;
                }
            }
            candidates.push((top, browser));
        }

        if let Some((_, b)) = candidates.iter().find(|(top, _)| *top == foreground) {
            return read_view(b, true, false);
        }
        let front = z_order().into_iter().find_map(|h| candidates.iter().find(|(top, _)| *top == h))?;
        read_view(&front.1, false, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever Explorer is doing (or if it isn't running at all), asking
    /// must not panic or hang, from any thread.
    #[test]
    fn query_is_safe_from_any_thread_and_returns_promptly() {
        let start = std::time::Instant::now();
        let here = Explorer.selection();
        let there = std::thread::spawn(|| Explorer.selection()).join().unwrap();
        assert!(start.elapsed() < Duration::from_secs(7));
        for s in [here, there].into_iter().flatten() {
            assert_eq!(s.source, "File Explorer");
            assert!(s.files.iter().all(|f| f.is_absolute()));
        }
    }

    #[test]
    fn variant_holds_an_i32() {
        let v = variant_i32(42);
        // SAFETY: reading the fields we just wrote.
        unsafe {
            assert_eq!(v.Anonymous.Anonymous.vt, VT_I4);
            assert_eq!(v.Anonymous.Anonymous.Anonymous.lVal, 42);
        }
    }
}
