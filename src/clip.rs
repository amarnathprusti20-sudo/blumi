//! Plain-text clipboard.

use windows::Win32::{
    Foundation::{HANDLE, HGLOBAL, HWND},
    System::{
        DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData},
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
    },
};

const CF_UNICODETEXT: u32 = 13;

pub fn set_text(hwnd: HWND, text: &str) -> bool {
    put(hwnd, text, false)
}

/// A password: kept out of Windows' clipboard history and cloud clipboard.
pub fn set_secret(hwnd: HWND, text: &str) -> bool {
    put(hwnd, text, true)
}

fn put(hwnd: HWND, text: &str, secret: bool) -> bool {
    let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() {
            return false;
        }
        let ok = (|| {
            EmptyClipboard().ok()?;
            let mem = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2).ok()?;
            let ptr = GlobalLock(mem) as *mut u16;
            if ptr.is_null() {
                return None;
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
            let _ = GlobalUnlock(mem);
            SetClipboardData(CF_UNICODETEXT, Some(HANDLE(mem.0))).ok()?;
            if secret {
                use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
                for name in [windows::core::w!("CanIncludeInClipboardHistory"), windows::core::w!("CanUploadToCloudClipboard")] {
                    let format = RegisterClipboardFormatW(name);
                    if let Ok(m) = GlobalAlloc(GMEM_MOVEABLE, 4) {
                        let p = GlobalLock(m) as *mut u32;
                        if !p.is_null() {
                            *p = 0;
                            let _ = GlobalUnlock(m);
                            let _ = SetClipboardData(format, Some(HANDLE(m.0)));
                        }
                    }
                }
                let ex = RegisterClipboardFormatW(windows::core::w!("ExcludeClipboardContentFromMonitorProcessing"));
                if let Ok(m) = GlobalAlloc(GMEM_MOVEABLE, 1) {
                    let _ = SetClipboardData(ex, Some(HANDLE(m.0)));
                }
            }
            Some(())
        })()
        .is_some();
        let _ = CloseClipboard();
        ok
    }
}

pub fn get_text(hwnd: HWND) -> Option<String> {
    unsafe {
        OpenClipboard(Some(hwnd)).ok()?;
        let out = (|| {
            let h = GetClipboardData(CF_UNICODETEXT).ok()?;
            let mem = HGLOBAL(h.0);
            let ptr = GlobalLock(mem) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let max = GlobalSize(mem) / 2;
            let len = (0..max).take_while(|&i| *ptr.add(i) != 0).count();
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
            let _ = GlobalUnlock(mem);
            Some(s)
        })();
        let _ = CloseClipboard();
        out
    }
}
