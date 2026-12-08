//! The foreground window (C# `ForegroundWatcher`): is it a fullscreen app over the island's monitor, does it reach
//! under the island, and the win-event hooks that tell the island window when to look again.

use std::sync::atomic::{AtomicIsize, Ordering};
use windows::Win32::Foundation::{HWND, RECT, WPARAM, LPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Posted to the island window: the foreground window changed (`EVENT_SYSTEM_FOREGROUND`, wparam = its HWND).
pub const WM_FOREGROUND: u32 = WM_APP + 2;
/// Posted to the island window: the foreground window moved or resized (F11, borderless fullscreen); debounce it.
pub const WM_FOREGROUND_MOVED: u32 = WM_APP + 3;

const SHELL_CLASSES: [&str; 4] = ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"];

/// The desktop and the taskbars never count as a window over the island.
pub fn is_shell_class(class: &str) -> bool {
    SHELL_CLASSES.contains(&class)
}

/// `window` covers the whole `monitor` and is not a maximized captioned window (with an auto-hidden taskbar a normal
/// maximized window also covers the monitor — that is not «fullscreen»).
pub fn covers_monitor(window: RECT, monitor: RECT, zoomed_with_caption: bool) -> bool {
    let covers = window.left <= monitor.left && window.top <= monitor.top && window.right >= monitor.right && window.bottom >= monitor.bottom;
    covers && !zoomed_with_caption
}

/// `window` reaches under the island: its top within `height` px of the monitor top, spanning the center ± `half_width`.
pub fn reaches_under_island(window: RECT, monitor: RECT, half_width: i32, height: i32) -> bool {
    let center = monitor.left + (monitor.right - monitor.left) / 2;
    window.top < monitor.top + height && window.bottom > monitor.top && window.left < center + half_width && window.right > center - half_width
}

/// The foreground window's visible bounds (DWM extended frame, else the window rect); None for none, our own, hidden or the shell.
fn foreground_bounds(own: HWND) -> Option<(HWND, RECT)> {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_invalid() || fg == own || !IsWindowVisible(fg).as_bool() {
            return None;
        }
        let mut class = [0u16; 64];
        let n = GetClassNameW(fg, &mut class).max(0) as usize;
        if is_shell_class(&String::from_utf16_lossy(&class[..n])) {
            return None;
        }
        let mut r = RECT::default();
        if DwmGetWindowAttribute(fg, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, size_of::<RECT>() as u32).is_err() && GetWindowRect(fg, &mut r).is_err() {
            return None;
        }
        Some((fg, r))
    }
}

/// A fullscreen app over `monitor`, or Windows reports a D3D full-screen app / presentation mode / busy.
pub fn is_fullscreen(own: HWND, monitor: RECT) -> bool {
    if let Ok(state) = unsafe { SHQueryUserNotificationState() } {
        if state == QUNS_BUSY || state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_PRESENTATION_MODE {
            return true;
        }
    }
    let Some((fg, r)) = foreground_bounds(own) else { return false };
    let zoomed_with_caption = unsafe { IsZoomed(fg).as_bool() && (GetWindowLongPtrW(fg, GWL_STYLE) as u32 & WS_CAPTION.0) == WS_CAPTION.0 };
    covers_monitor(r, monitor, zoomed_with_caption)
}

/// The foreground window reaches under the island (a maximized browser's tabs, for one).
pub fn is_under_island(own: HWND, monitor: RECT, half_width: i32, height: i32) -> bool {
    foreground_bounds(own).is_some_and(|(_, r)| reaches_under_island(r, monitor, half_width, height))
}

pub fn reassert_topmost(own: HWND) {
    unsafe { _ = SetWindowPos(own, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER) };
}

/// Where the hooks post; one island window per process.
static TARGET: AtomicIsize = AtomicIsize::new(0);

unsafe extern "system" fn on_event(_: HWINEVENTHOOK, event: u32, hwnd: HWND, id_object: i32, id_child: i32, _: u32, _: u32) {
    let target = HWND(TARGET.load(Ordering::Acquire) as *mut _);
    if target.is_invalid() {
        return;
    }
    let msg = match event {
        EVENT_SYSTEM_FOREGROUND => WM_FOREGROUND,
        EVENT_OBJECT_LOCATIONCHANGE if id_object == OBJID_WINDOW.0 && id_child == 0 && hwnd == unsafe { GetForegroundWindow() } => WM_FOREGROUND_MOVED,
        _ => return,
    };
    unsafe { _ = PostMessageW(Some(target), msg, WPARAM(hwnd.0 as usize), LPARAM(0)) };
}

/// `EVENT_SYSTEM_FOREGROUND` for everyone plus location changes of the foreground process; both arrive as posted
/// messages on the island window. Create on the UI thread (out-of-context hooks are delivered to its message loop).
pub struct Watcher {
    fg_hook: HWINEVENTHOOK,
    loc_hook: HWINEVENTHOOK,
    loc_pid: u32,
}

impl Watcher {
    pub fn new(island: HWND) -> Self {
        TARGET.store(island.0 as isize, Ordering::Release);
        let fg_hook = unsafe { SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(on_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS) };
        if fg_hook.is_invalid() {
            crate::app::log::warn("SetWinEventHook(FOREGROUND) failed");
        }
        let mut w = Self { fg_hook, loc_hook: HWINEVENTHOOK::default(), loc_pid: 0 };
        w.follow(unsafe { GetForegroundWindow() });
        w
    }

    /// Hooks location changes of `fg`'s process (not ours), dropping the previous one.
    pub fn follow(&mut self, fg: HWND) {
        if fg.is_invalid() {
            return;
        }
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(fg, Some(&mut pid)) };
        if pid == self.loc_pid && !self.loc_hook.is_invalid() {
            return;
        }
        if !self.loc_hook.is_invalid() {
            unsafe { _ = UnhookWinEvent(self.loc_hook) };
        }
        self.loc_pid = pid;
        self.loc_hook = if pid == std::process::id() {
            HWINEVENTHOOK::default()
        } else {
            unsafe { SetWinEventHook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, None, Some(on_event), pid, 0, WINEVENT_OUTOFCONTEXT) }
        };
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        for h in [self.fg_hook, self.loc_hook] {
            if !h.is_invalid() {
                unsafe { _ = UnhookWinEvent(h) };
            }
        }
        TARGET.store(0, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONITOR: RECT = RECT { left: 1920, top: 0, right: 3840, bottom: 1080 };

    fn r(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT { left, top, right, bottom }
    }

    #[test]
    fn fullscreen_means_covering_the_monitor_but_not_a_maximized_captioned_window() {
        assert!(covers_monitor(MONITOR, MONITOR, false), "borderless fullscreen");
        assert!(covers_monitor(r(1912, -8, 3848, 1088), MONITOR, false), "bigger than the monitor still covers it");
        assert!(!covers_monitor(MONITOR, MONITOR, true), "maximized with a caption over an auto-hidden taskbar");
        assert!(!covers_monitor(r(1920, 0, 3840, 1040), MONITOR, false), "maximized above a visible taskbar");
        assert!(!covers_monitor(r(0, 0, 1920, 1080), MONITOR, false), "fullscreen on the other monitor");
        assert!(is_shell_class("WorkerW") && is_shell_class("Shell_SecondaryTrayWnd") && !is_shell_class("Chrome_WidgetWin_1"));
    }

    #[test]
    fn under_island_is_a_window_top_within_the_probe_height_over_the_center() {
        let (half, h) = (210, 44); // compact max 420 / 2, TopGap + 36 at 100 %
        assert!(reaches_under_island(r(1920, 0, 3840, 1040), MONITOR, half, h), "a maximized browser");
        assert!(reaches_under_island(r(2600, 43, 3200, 900), MONITOR, half, h), "top just inside the probe");
        assert!(!reaches_under_island(r(2600, 44, 3200, 900), MONITOR, half, h), "top just below it");
        assert!(!reaches_under_island(r(1920, 0, 2660, 1040), MONITOR, half, h), "left half only, clear of the island");
        assert!(!reaches_under_island(r(0, 0, 1920, 1080), MONITOR, half, h), "another monitor");
    }
}
