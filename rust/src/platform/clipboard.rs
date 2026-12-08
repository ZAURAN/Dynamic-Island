//! Clipboard text (`CF_UNICODETEXT`): copy the answer, paste into the chat input.

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

const CF_UNICODETEXT: u32 = 13;

/// Another program may hold the clipboard for a moment: a few tries.
fn open() -> bool {
    for _ in 0..10 {
        if unsafe { OpenClipboard(None) }.is_ok() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    crate::app::log::warn("clipboard: busy");
    false
}

/// The clipboard text, None if there is no text (or the clipboard is busy).
pub fn get_text() -> Option<String> {
    if !open() {
        return None;
    }
    let text = unsafe {
        GetClipboardData(CF_UNICODETEXT).ok().and_then(|h| {
            let mem = HGLOBAL(h.0);
            let p = GlobalLock(mem) as *const u16;
            if p.is_null() {
                return None;
            }
            let len = (0..).take_while(|&i| *p.add(i) != 0).count();
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
            _ = GlobalUnlock(mem);
            Some(s)
        })
    };
    unsafe { _ = CloseClipboard() };
    text
}

/// Puts `s` on the clipboard; false if it could not.
pub fn set_text(s: &str) -> bool {
    if !open() {
        return false;
    }
    let units: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
    let ok = unsafe {
        _ = EmptyClipboard();
        match GlobalAlloc(GMEM_MOVEABLE, units.len() * 2) {
            Ok(mem) => {
                let p = GlobalLock(mem) as *mut u16;
                let ok = !p.is_null() && {
                    std::ptr::copy_nonoverlapping(units.as_ptr(), p, units.len());
                    _ = GlobalUnlock(mem);
                    SetClipboardData(CF_UNICODETEXT, Some(HANDLE(mem.0))).is_ok()
                };
                if !ok {
                    _ = GlobalFree(Some(mem)); // the system owns it only after a successful SetClipboardData
                }
                ok
            }
            Err(_) => false,
        }
    };
    unsafe { _ = CloseClipboard() };
    if !ok {
        crate::app::log::warn("clipboard: copy failed");
    }
    ok
}
