//! Tray icon and menu (C# `TrayIcon`): «Настройки», «Скрыть остров / Показать остров», «Перезапустить», «Выход»;
//! double click → settings. The icon is the exe's icon resource 1; tip «Dynamic Island». A hidden top-level window
//! gets the icon's callbacks and `TaskbarCreated` (Explorer restarted) → the icon is added again. UI thread only.

use crate::app::{log, with_app, App};
use crate::features::guard;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetSystemMetricsForDpi};
use windows::Win32::UI::Shell::{Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_SETVERSION, NOTIFYICONDATAW, NOTIFYICON_VERSION_4};
use windows::Win32::UI::WindowsAndMessaging::*;

const WM_TRAY: u32 = WM_APP + 0x51;
const ICON_ID: u32 = 1;
const CMD_SETTINGS: usize = 1;
const CMD_HIDE: usize = 2;
const CMD_RESTART: usize = 3;
const CMD_EXIT: usize = 4;

/// The hide item's label.
pub fn hide_text(hidden: bool) -> &'static str {
    if hidden {
        "Показать остров"
    } else {
        "Скрыть остров"
    }
}

pub struct Tray {
    hwnd: HWND,
    icon: HICON,
}

impl Tray {
    /// Creates the callback window and shows the icon. None only without a window; if Explorer is not up yet,
    /// `TaskbarCreated` adds the icon later.
    pub fn install(_app: &App) -> Option<Tray> {
        unsafe {
            let instance = GetModuleHandleW(None).ok()?;
            let class = w!("DynamicIslandRust.Tray");
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: instance.into(), lpszClassName: class, ..Default::default() });
            let hwnd = match CreateWindowExW(WS_EX_TOOLWINDOW, class, w!("Dynamic Island"), WS_POPUP, 0, 0, 0, 0, None, None, Some(instance.into()), None) {
                Ok(h) => h,
                Err(e) => {
                    log::warn(format!("tray: no window: {e}"));
                    return None;
                }
            };
            let size = GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForSystem());
            let icon = match LoadImageW(Some(instance.into()), PCWSTR(1 as _), IMAGE_ICON, size, size, LR_DEFAULTCOLOR) {
                Ok(h) => HICON(h.0),
                Err(e) => {
                    log::warn(format!("tray: no app icon: {e}"));
                    LoadIconW(None, IDI_APPLICATION).unwrap_or_default()
                }
            };
            let tray = Tray { hwnd, icon };
            if !tray.add() {
                log::warn("tray: icon not added yet (waiting for Explorer)");
            }
            Some(tray)
        }
    }

    fn data(&self) -> NOTIFYICONDATAW {
        let mut d = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: self.hwnd, uID: ICON_ID, ..Default::default() };
        d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        d
    }

    /// NIM_ADD + version 4 (callbacks carry WM_CONTEXTMENU / WM_LBUTTONDBLCLK and the anchor point).
    fn add(&self) -> bool {
        let mut d = self.data();
        d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        d.uCallbackMessage = WM_TRAY;
        d.hIcon = self.icon;
        for (dst, src) in d.szTip.iter_mut().zip("Dynamic Island".encode_utf16()) {
            *dst = src;
        }
        unsafe { Shell_NotifyIconW(NIM_ADD, &d).as_bool() && Shell_NotifyIconW(NIM_SETVERSION, &d).as_bool() }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            _ = Shell_NotifyIconW(NIM_DELETE, &self.data()); // no ghost icon left in the tray
            _ = DestroyWindow(self.hwnd);
            _ = DestroyIcon(self.icon);
        }
    }
}

/// The menu at `at` (screen pixels); the picked command or 0.
unsafe fn show_menu(hwnd: HWND, at: POINT, hidden: bool) -> usize {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return 0 };
        let hide: Vec<u16> = hide_text(hidden).encode_utf16().chain([0]).collect();
        _ = AppendMenuW(menu, MF_STRING, CMD_SETTINGS, w!("Настройки"));
        _ = AppendMenuW(menu, MF_STRING, CMD_HIDE, PCWSTR(hide.as_ptr()));
        _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        _ = AppendMenuW(menu, MF_STRING, CMD_RESTART, w!("Перезапустить"));
        _ = AppendMenuW(menu, MF_STRING, CMD_EXIT, w!("Выход"));
        // the menu closes on a click elsewhere only while our window is in front
        _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, at.x, at.y, None, hwnd, None).0 as usize;
        _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        _ = DestroyMenu(menu);
        cmd
    }
}

fn run(cmd: usize) {
    let action: fn(&mut App) = match cmd {
        CMD_SETTINGS => App::open_settings,
        CMD_HIDE => App::toggle_hidden,
        CMD_RESTART => App::restart,
        CMD_EXIT => App::quit,
        _ => return,
    };
    with_app(|app| guard("tray command", || action(app)));
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    static TASKBAR_CREATED: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    let taskbar_created = *TASKBAR_CREATED.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });
    if msg == WM_TRAY {
        match (l.0 & 0xFFFF) as u32 {
            WM_CONTEXTMENU => {
                // the anchor point: signed x, y in the low and high words of wParam
                let at = POINT { x: (w.0 & 0xFFFF) as u16 as i16 as i32, y: ((w.0 >> 16) & 0xFFFF) as u16 as i16 as i32 };
                let hidden = with_app(|app| app.is_hidden_by_user()).unwrap_or(false);
                run(unsafe { show_menu(hwnd, at, hidden) });
            }
            WM_LBUTTONDBLCLK => run(CMD_SETTINGS),
            _ => {}
        }
        return LRESULT(0);
    }
    if msg == taskbar_created && taskbar_created != 0 {
        if with_app(|app| app.tray.as_ref().map(Tray::add)).flatten() != Some(true) {
            log::warn("tray: icon not re-added after Explorer restart");
        }
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

