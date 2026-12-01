//! Shell services: open, reveal, links, the installer hand-off, and a helper
//! to run COM code safely from any thread.

use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
use windows::Win32::UI::Shell::{ILFree, SHOpenFolderAndSelectItems, SHParseDisplayName, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SW_SHOWNORMAL};

/// Run `f` on a fresh thread with its own single-threaded COM apartment.
///
/// Shell objects need an STA, and the caller's thread may already have a
/// different apartment (or be the UI thread, which must not block on
/// Explorer). The returned receiver yields `f`'s result; callers that don't
/// care simply drop it.
pub fn in_com_thread<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> mpsc::Receiver<T> {
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new().name("nutshell-shell".into()).spawn(move || {
        // SAFETY: initialise COM for this thread only, and undo it after `f`
        // (and every COM object it created) has finished.
        let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        let result = f();
        if init.is_ok() {
            unsafe { CoUninitialize() };
        }
        let _ = tx.send(result);
    });
    if let Err(e) = spawned {
        log::warn!("couldn't start shell thread: {e}");
    }
    rx
}

/// `ShellExecuteW(verb "open")`. Success is a value greater than 32.
fn shell_open(target: &HSTRING, directory: Option<&HSTRING>) -> Result<(), String> {
    let dir = directory.map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr()));
    // SAFETY: all strings are NUL-terminated HSTRINGs that outlive the call.
    let code = unsafe { ShellExecuteW(None, w!("open"), PCWSTR(target.as_ptr()), PCWSTR::null(), dir, SW_SHOWNORMAL) };
    let code = code.0 as isize;
    if code > 32 {
        Ok(())
    } else {
        Err(format!("ShellExecute failed with code {code}"))
    }
}

pub fn open(path: &Path) {
    let target = HSTRING::from(path.as_os_str());
    in_com_thread(move || {
        if let Err(e) = shell_open(&target, None) {
            log::warn!("couldn't open {target}: {e}");
        }
    });
}

pub fn open_uri(uri: &str) {
    let target = HSTRING::from(uri);
    in_com_thread(move || {
        if let Err(e) = shell_open(&target, None) {
            log::warn!("couldn't open link: {e}");
        }
    });
}

/// Open the containing folder in Explorer with `path` selected.
pub fn reveal(path: &Path) {
    let target = HSTRING::from(path.as_os_str());
    let parent = path.parent().map(|p| HSTRING::from(p.as_os_str()));
    in_com_thread(move || {
        let mut pidl = std::ptr::null_mut();
        // SAFETY: SHParseDisplayName allocates `pidl`, which we free with
        // ILFree after Explorer has been asked to show it.
        let shown = unsafe {
            SHParseDisplayName(PCWSTR(target.as_ptr()), None, &mut pidl, 0, None).and_then(|()| {
                let r = SHOpenFolderAndSelectItems(pidl, None, 0);
                ILFree(Some(pidl));
                r
            })
        };
        if let Err(e) = shown {
            log::warn!("couldn't reveal {target}: {e}");
            if let Some(parent) = parent {
                let _ = shell_open(&parent, None);
            }
        }
    });
}

/// Launch a downloaded (already verified) setup program. Its own UI takes
/// over from here; Windows shows a UAC prompt if it asks for elevation.
/// The app should quit afterwards so the installer can replace its files.
pub fn open_installer(package: &Path) -> Result<&'static str, String> {
    let is_exe = package.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"));
    if !is_exe || !package.is_file() {
        return Err("The downloaded update isn't a Windows installer.".into());
    }
    let target = HSTRING::from(package.as_os_str());
    let dir = package.parent().map(|p| HSTRING::from(p.as_os_str()));
    in_com_thread(move || shell_open(&target, dir.as_ref()))
        .recv_timeout(Duration::from_secs(60))
        .map_err(|_| "The installer didn't start.".to_string())?
        .map_err(|e| format!("Couldn't start the installer: {e}"))?;
    Ok("Nutshell Setup")
}

/// True while the Explorer shell (taskbar) is running.
pub fn explorer_running() -> bool {
    // SAFETY: simple window lookup by class name.
    unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) }.is_ok_and(|h| !h.is_invalid())
}
