//! The shell's icon for a file type, as RGBA pixels at about the size asked.

use std::path::Path;
use std::time::Duration;

use windows::core::HSTRING;
use windows::Win32::Graphics::Gdi::{DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ};
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
use windows::Win32::UI::Shell::{SHGetFileInfoW, SHGetImageList, SHFILEINFOW, SHGFI_SYSICONINDEX, SHGFI_USEFILEATTRIBUTES, SHIL_EXTRALARGE, SHIL_JUMBO};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO};

/// (width, height, RGBA pixels). Runs on a COM thread; gives up after 1 s.
pub fn for_path(path: &Path, size: u32) -> Option<(u32, u32, Vec<u8>)> {
    let path = path.to_path_buf();
    super::shell::in_com_thread(move || icon(&path, size)).recv_timeout(Duration::from_secs(1)).ok().flatten()
}

fn icon(path: &Path, size: u32) -> Option<(u32, u32, Vec<u8>)> {
    // SAFETY: shell/GDI calls with valid parameters; every handle we get
    // (icon, bitmaps, DC) is released before returning.
    unsafe {
        let mut info = SHFILEINFOW::default();
        // USEFILEATTRIBUTES: by extension only, without opening the file.
        let ok = SHGetFileInfoW(
            &HSTRING::from(path.as_os_str()),
            FILE_ATTRIBUTE_NORMAL,
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_SYSICONINDEX | SHGFI_USEFILEATTRIBUTES,
        );
        if ok == 0 {
            return None;
        }
        let list: IImageList = SHGetImageList(if size <= 48 { SHIL_EXTRALARGE } else { SHIL_JUMBO } as i32).ok()?;
        let hicon = list.GetIcon(info.iIcon, ILD_TRANSPARENT.0).ok()?;
        let mut ii = ICONINFO::default();
        let got = GetIconInfo(hicon, &mut ii).is_ok();
        let mut out = None;
        if got && !ii.hbmColor.is_invalid() {
            let mut bm = BITMAP::default();
            if GetObjectW(HGDIOBJ(ii.hbmColor.0), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut _)) != 0 {
                let (w, h) = (bm.bmWidth.max(0) as u32, bm.bmHeight.max(0) as u32);
                let mut bmi = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: w as i32,
                        biHeight: -(h as i32), // top-down
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let mut px = vec![0u8; (w * h * 4) as usize];
                let dc = GetDC(None);
                let lines = GetDIBits(dc, ii.hbmColor, 0, h, Some(px.as_mut_ptr() as *mut _), &mut bmi, DIB_RGB_COLORS);
                ReleaseDC(None, dc);
                if lines == h as i32 {
                    for i in (0..px.len()).step_by(4) {
                        px.swap(i, i + 2); // BGRA → RGBA
                    }
                    out = Some(crate::file_icon::fit(w, h, px, size));
                }
            }
        }
        if !ii.hbmColor.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(ii.hbmColor.0));
        }
        if !ii.hbmMask.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(ii.hbmMask.0));
        }
        let _ = DestroyIcon(hicon);
        out
    }
}
