//! Files dragged onto the island: an OLE `IDropTarget` registered on the island window (`RegisterDragDrop`, `CF_HDROP`).
//! Built by hand (vtable + refcount) — `#[implement]` would need `windows-core` as a direct dependency.
//! OLE calls it on the UI thread; it forwards to the app through `with_app`.

use crate::app::with_app;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use windows::core::{Interface, GUID, HRESULT, IUnknown, IUnknown_Vtbl};
use windows::Win32::Foundation::{E_NOINTERFACE, E_POINTER, HWND, POINTL, S_OK};
use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::Ole::{IDropTarget, IDropTarget_Vtbl, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop, CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

#[repr(C)]
struct Target {
    vtbl: &'static IDropTarget_Vtbl,
    refs: AtomicU32,
}

static VTBL: IDropTarget_Vtbl = IDropTarget_Vtbl {
    base__: IUnknown_Vtbl { QueryInterface: query, AddRef: add_ref, Release: release },
    DragEnter: drag_enter,
    DragOver: drag_over,
    DragLeave: drag_leave,
    Drop: drop_files,
};

unsafe extern "system" fn query(this: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
    if out.is_null() || iid.is_null() {
        return E_POINTER;
    }
    let iid = unsafe { *iid };
    if iid == IUnknown::IID || iid == IDropTarget::IID {
        unsafe { add_ref(this) };
        unsafe { *out = this };
        S_OK
    } else {
        unsafe { *out = std::ptr::null_mut() };
        E_NOINTERFACE
    }
}

unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
    unsafe { &*(this as *const Target) }.refs.fetch_add(1, Ordering::AcqRel) + 1
}

unsafe extern "system" fn release(this: *mut c_void) -> u32 {
    let left = unsafe { &*(this as *const Target) }.refs.fetch_sub(1, Ordering::AcqRel) - 1;
    if left == 0 {
        drop(unsafe { Box::from_raw(this as *mut Target) });
    }
    left
}

fn hdrop_format() -> FORMATETC {
    FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 }
}

fn has_files(data: *mut c_void) -> bool {
    let Some(data) = (unsafe { IDataObject::from_raw_borrowed(&data) }) else { return false };
    (unsafe { data.QueryGetData(&hdrop_format()) }) == S_OK
}

fn paths(data: *mut c_void) -> Vec<PathBuf> {
    let Some(data) = (unsafe { IDataObject::from_raw_borrowed(&data) }) else { return Vec::new() };
    let Ok(mut medium) = (unsafe { data.GetData(&hdrop_format()) }) else { return Vec::new() };
    let drop = HDROP(unsafe { medium.u.hGlobal }.0);
    let n = unsafe { DragQueryFileW(drop, u32::MAX, None) };
    let mut out = Vec::with_capacity(n as usize);
    for i in 0..n {
        let len = unsafe { DragQueryFileW(drop, i, None) } as usize;
        let mut buf = vec![0u16; len + 1];
        let got = unsafe { DragQueryFileW(drop, i, Some(&mut buf)) } as usize;
        out.push(PathBuf::from(String::from_utf16_lossy(&buf[..got])));
    }
    unsafe { ReleaseStgMedium(&mut medium) };
    out
}

fn effect(out: *mut DROPEFFECT, accepted: bool) {
    if !out.is_null() {
        unsafe { *out = if accepted { DROPEFFECT_COPY } else { DROPEFFECT_NONE } };
    }
}

unsafe extern "system" fn drag_enter(_: *mut c_void, data: *mut c_void, _: MODIFIERKEYS_FLAGS, _: POINTL, out: *mut DROPEFFECT) -> HRESULT {
    let accepted = has_files(data) && with_app(|app| app.drag_enter()).unwrap_or(false);
    effect(out, accepted);
    S_OK
}

unsafe extern "system" fn drag_over(_: *mut c_void, _: MODIFIERKEYS_FLAGS, _: POINTL, out: *mut DROPEFFECT) -> HRESULT {
    effect(out, with_app(|app| app.island.is_dragging()).unwrap_or(false));
    S_OK
}

unsafe extern "system" fn drag_leave(_: *mut c_void) -> HRESULT {
    with_app(|app| app.drag_end(&[]));
    S_OK
}

unsafe extern "system" fn drop_files(_: *mut c_void, data: *mut c_void, _: MODIFIERKEYS_FLAGS, _: POINTL, out: *mut DROPEFFECT) -> HRESULT {
    let files = paths(data);
    let taken = with_app(|app| app.drag_end(&files)).unwrap_or(false);
    effect(out, taken);
    S_OK
}

/// Registered while alive; revoked on drop.
pub struct DropTarget {
    hwnd: HWND,
    _target: IDropTarget,
}

impl DropTarget {
    /// Needs `OleInitialize` on this thread first.
    pub fn register(hwnd: HWND) -> Option<Self> {
        let raw = Box::into_raw(Box::new(Target { vtbl: &VTBL, refs: AtomicU32::new(1) }));
        let target = unsafe { IDropTarget::from_raw(raw as *mut c_void) };
        match unsafe { RegisterDragDrop(hwnd, &target) } {
            Ok(()) => Some(Self { hwnd, _target: target }),
            Err(e) => {
                crate::app::log::warn(format!("RegisterDragDrop failed, no file drops: {e}"));
                None
            }
        }
    }
}

impl Drop for DropTarget {
    fn drop(&mut self) {
        unsafe { _ = RevokeDragDrop(self.hwnd) };
    }
}
