//! System-wide hotkeys: `RegisterHotKey` + `MOD_NOREPEAT` on a message-only window (C# `HotkeyService`).
//! Callbacks run on the creating (UI) thread from the message loop. UI thread only; dropping it releases every hotkey.

use crate::app::log;
use std::cell::RefCell;
use std::collections::HashMap;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_NOREPEAT};
use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE, WM_HOTKEY, WNDCLASSW};

thread_local! {
    /// Hotkey id → callback; ids are unique across services on this thread.
    static ACTIONS: RefCell<HashMap<i32, std::rc::Rc<dyn Fn()>>> = RefCell::new(HashMap::new());
    static NEXT_ID: std::cell::Cell<i32> = const { std::cell::Cell::new(1) };
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_HOTKEY {
        // cloned out first: the callback may register or unregister hotkeys
        if let Some(action) = ACTIONS.with(|a| a.borrow().get(&(w.0 as i32)).cloned()) {
            crate::features::guard("hotkey", || action());
        }
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

pub struct HotkeyService {
    hwnd: HWND,
    /// `(mods, vk)` → id.
    ids: HashMap<(u32, u32), i32>,
}

impl HotkeyService {
    pub fn new() -> Option<Self> {
        unsafe {
            let instance = GetModuleHandleW(None).ok()?;
            let class = w!("DynamicIslandRust.Hotkeys");
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: instance.into(), lpszClassName: class, ..Default::default() });
            match CreateWindowExW(WINDOW_EX_STYLE(0), class, w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(instance.into()), None) {
                Ok(hwnd) => Some(Self { hwnd, ids: HashMap::new() }),
                Err(e) => {
                    log::warn(format!("hotkeys: no message window: {e}"));
                    None
                }
            }
        }
    }

    /// `mods` = `MOD_ALT | MOD_CONTROL | MOD_SHIFT | MOD_WIN`. False (logged) when another program owns the combo.
    pub fn register(&mut self, mods: u32, vk: u32, callback: impl Fn() + 'static) -> bool {
        self.unregister(mods, vk);
        let id = NEXT_ID.with(|n| n.replace(n.get() + 1));
        if let Err(e) = unsafe { RegisterHotKey(Some(self.hwnd), id, HOT_KEY_MODIFIERS(mods) | MOD_NOREPEAT, vk) } {
            log::warn(format!("hotkey mods={mods:#x} vk={vk:#x} is taken by another app: {e}"));
            return false;
        }
        self.ids.insert((mods, vk), id);
        ACTIONS.with(|a| a.borrow_mut().insert(id, std::rc::Rc::new(callback)));
        true
    }

    pub fn unregister(&mut self, mods: u32, vk: u32) {
        if let Some(id) = self.ids.remove(&(mods, vk)) {
            ACTIONS.with(|a| a.borrow_mut().remove(&id));
            unsafe { _ = UnregisterHotKey(Some(self.hwnd), id) };
        }
    }
}

impl Drop for HotkeyService {
    fn drop(&mut self) {
        for (mods, vk) in self.ids.keys().copied().collect::<Vec<_>>() {
            self.unregister(mods, vk);
        }
        unsafe { _ = DestroyWindow(self.hwnd) };
    }
}
