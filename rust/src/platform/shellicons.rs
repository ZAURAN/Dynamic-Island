//! File icons for the shelf (`SHGetFileInfoW`) as premultiplied BGRA for `Draw::image`.
//! By name only (`SHGFI_USEFILEATTRIBUTES`): no disk access, so a dead network share never freezes the UI thread.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use windows::core::PCWSTR;
use windows::Win32::Graphics::Gdi::{CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
use windows::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_USEFILEATTRIBUTES};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

/// Premultiplied BGRA pixels; `id` is stable per icon (the `Draw::image` cache key).
pub struct Icon {
    pub id: u64,
    pub bgra: Vec<u8>,
    pub w: u32,
    pub h: u32,
}

thread_local! { static CACHE: RefCell<HashMap<String, Option<Rc<Icon>>>> = RefCell::new(HashMap::new()); }

/// The shell's 32-px icon for a file named like `path` (by its extension) or for a folder; cached per kind.
pub fn icon(path: &str, folder: bool) -> Option<Rc<Icon>> {
    let ext = std::path::Path::new(path).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    // .exe, .lnk and .ico have their own icons, but reading them means disk access: the generic one stands in
    let key = if folder { "<folder>".to_string() } else { ext };
    CACHE.with(|c| {
        if let Some(found) = c.borrow().get(&key) {
            return found.clone();
        }
        let id = 0x5E1F_0000_0000_0000 | (c.borrow().len() as u64);
        let made = load(&key, folder, id).map(Rc::new);
        c.borrow_mut().insert(key, made.clone());
        made
    })
}

fn load(key: &str, folder: bool, id: u64) -> Option<Icon> {
    let name: Vec<u16> = if folder { "folder".to_string() } else { format!("file.{key}") }.encode_utf16().chain([0]).collect();
    let attrs = if folder { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_NORMAL };
    let mut info = SHFILEINFOW::default();
    let ok = unsafe { SHGetFileInfoW(PCWSTR(name.as_ptr()), attrs, Some(&mut info), size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON | SHGFI_USEFILEATTRIBUTES) };
    if ok == 0 || info.hIcon.is_invalid() {
        return None;
    }
    let icon = unsafe { to_bgra(info.hIcon) };
    unsafe { _ = DestroyIcon(info.hIcon) };
    icon.map(|(bgra, w, h)| Icon { id, bgra, w, h })
}

unsafe fn to_bgra(hicon: HICON) -> Option<(Vec<u8>, u32, u32)> {
    let mut ii = ICONINFO::default();
    GetIconInfo(hicon, &mut ii).ok()?;
    let dc = CreateCompatibleDC(None);
    let result = (|| {
        if ii.hbmColor.is_invalid() {
            return None; // monochrome icon: not worth it
        }
        let mut bm = BITMAP::default();
        if GetObjectW(ii.hbmColor.into(), size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as _)) == 0 {
            return None;
        }
        let (w, h) = (bm.bmWidth.max(0) as u32, bm.bmHeight.max(0) as u32);
        let mut px = pixels(dc, ii.hbmColor, w, h)?;
        if px.chunks_exact(4).all(|p| p[3] == 0) {
            // no alpha channel: the mask says what is transparent (white = see-through)
            let mask = pixels(dc, ii.hbmMask, w, h)?;
            for (p, m) in px.chunks_exact_mut(4).zip(mask.chunks_exact(4)) {
                p[3] = if m[0] == 0 { 255 } else { 0 };
            }
        }
        for p in px.chunks_exact_mut(4) {
            let a = p[3] as u32;
            for c in &mut p[..3] {
                *c = (*c as u32 * a / 255) as u8;
            }
        }
        Some((px, w, h))
    })();
    _ = DeleteDC(dc);
    _ = DeleteObject(ii.hbmColor.into());
    _ = DeleteObject(ii.hbmMask.into());
    result
}

/// `bitmap` as 32-bit top-down BGRA.
unsafe fn pixels(dc: HDC, bitmap: HBITMAP, w: u32, h: u32) -> Option<Vec<u8>> {
    if w == 0 || h == 0 {
        return None;
    }
    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w as i32, biHeight: -(h as i32), biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
        ..Default::default()
    };
    let mut px = vec![0u8; (w * h * 4) as usize];
    let lines = GetDIBits(dc, bitmap, 0, h, Some(px.as_mut_ptr() as _), &mut bmi, DIB_RGB_COLORS);
    (lines == h as i32).then_some(px)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_and_folders_get_a_visible_icon_without_touching_the_disk() {
        // neither path exists: icons come by name alone
        for (path, folder) in [("Z:\\nowhere\\Отчёт.pdf", false), ("Z:\\nowhere\\Лендинг", true)] {
            let icon = icon(path, folder).expect("an icon");
            assert!(icon.w >= 16 && icon.h >= 16);
            assert_eq!(icon.bgra.len(), (icon.w * icon.h * 4) as usize);
            assert!(icon.bgra.chunks_exact(4).any(|p| p[3] > 0), "some opaque pixels");
            assert!(icon.bgra.chunks_exact(4).any(|p| p[3] == 0), "a transparent background");
        }
        let a = icon("a.PDF", false).unwrap();
        assert!(Rc::ptr_eq(&a, &icon("b.pdf", false).unwrap()), "cached per extension");
        assert_ne!(a.id, icon("x", true).unwrap().id);
    }
}
