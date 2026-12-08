//! Dragging a file out of the island into Explorer or an app: the shell's data object for the file (`CF_HDROP` and
//! the shell formats) handed to `SHDoDragDrop` — `DoDragDrop` with the shell's drop source and drag image.

use std::path::Path;
use windows::core::{Result, HSTRING};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::Ole::{IDropSource, DROPEFFECT_COPY};
use windows::Win32::UI::Input::KeyboardAndMouse::GetCapture;
use windows::Win32::UI::Shell::{IShellItem, SHCreateItemFromParsingName, SHDoDragDrop, BHID_DataObject};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CAPTURECHANGED};

/// The shell data object for an existing file or folder.
pub fn data_object(path: &Path) -> Result<IDataObject> {
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
        item.BindToHandler(None, &BHID_DataObject)
    }
}

/// Runs the modal drag of `path` (UI thread, `OleInitialize`d, left button down). Returns when the user drops.
pub fn drag_out(path: &Path) -> Result<()> {
    let data = data_object(path)?;
    // the window that holds the mouse (the island) misses the capture change: the drag runs inside its own handler
    let owner = unsafe { GetCapture() };
    let result = unsafe { SHDoDragDrop(None, &data, None::<&IDropSource>, DROPEFFECT_COPY) };
    if !owner.is_invalid() {
        unsafe { _ = PostMessageW(Some(owner), WM_CAPTURECHANGED, WPARAM(0), LPARAM(0)) };
    }
    result.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
    use windows::Win32::System::Ole::CF_HDROP;

    #[test]
    fn a_file_becomes_a_data_object_with_a_file_drop() {
        unsafe { _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let file = std::env::temp_dir().join(format!("di-dragout-{}.txt", std::process::id()));
        std::fs::write(&file, "x").unwrap();
        let data = data_object(&file).expect("a data object");
        let format = FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
        assert_eq!(unsafe { data.QueryGetData(&format) }, windows::Win32::Foundation::S_OK, "CF_HDROP offered");
        _ = std::fs::remove_file(&file);
        assert!(data_object(&file.with_extension("gone")).is_err(), "a missing file cannot be dragged");
    }
}
