//! The settings window (task 09): «Настройки» as in C# `SettingsWindow` — a second, ordinary top-level window painted
//! with the island's `Draw` (its own swap chain), light or dark after Windows' `AppsUseLightTheme`, live on theme
//! changes. One window per app (`open_or_focus`); closing it leaves the island running. What it shows and does is
//! `page`; this file is the Win32 side.

mod page;

use crate::agents::connections::Connections;
use crate::app::{log, with_app, App};
use crate::chat::hotkey;
use crate::platform::registry;
use crate::ui::render::{error, render_to_bitmap, Gfx, Measure};
use crate::ui::stage::reduced_motion;
use page::{Inputs, Ui};
use std::path::Path;
use std::rc::Rc;
use std::time::Instant;
use windows::core::{Result, BOOL, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, InvalidateRect, MonitorFromPoint, ScreenToClient, ValidateRect, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, ReleaseCapture, SetCapture, VK_CONTROL, VK_SHIFT, VK_TAB};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const PERSONALIZE_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const FRAME_TIMER: usize = 1;
const POLL_TIMER: usize = 2;
/// Window size in DIP, as the C# window's (outer).
const SIZE: (f64, f64) = (760.0, 640.0);
const MIN_SIZE: (f64, f64) = (620.0, 420.0);
/// The swap chain grows in steps, so a drag-resize rarely recreates it.
const BUFFER_STEP: u32 = 256;

/// `AppsUseLightTheme` under `key` (HKCU): 0 → dark; anything else or missing → light.
pub fn apps_use_light_theme(key: &str) -> bool {
    registry::read_dword(registry::HKCU, key, "AppsUseLightTheme") != Some(0)
}

/// The open window; lives in `App::settings_window`.
pub struct SettingsWindow {
    hwnd: HWND,
    gfx: Option<Gfx>,
    /// Swap chain size in pixels (≥ the client area).
    buffer: (u32, u32),
    /// DPI / 96.
    scale: f64,
    ui: Ui,
    last_frame: Instant,
    /// Hotkey version and connections serial last shown.
    seen: (u64, u64),
}

/// Opens the window, or brings the open one to the front (tray «Настройки», a second launch, `--settings`).
pub fn open_or_focus(app: &mut App) {
    if let Some(win) = &app.settings_window {
        unsafe {
            if IsIconic(win.hwnd).as_bool() {
                _ = ShowWindow(win.hwnd, SW_RESTORE);
            }
            _ = SetForegroundWindow(win.hwnd);
        }
        return;
    }
    match SettingsWindow::create(app) {
        Ok(win) => {
            let hwnd = win.hwnd;
            app.settings_window = Some(win);
            unsafe {
                _ = ShowWindow(hwnd, SW_SHOW);
                _ = SetForegroundWindow(hwnd);
            }
            log::info("settings window opened");
        }
        Err(e) => log::error(format!("open settings: {e}")),
    }
}

fn round_up(px: u32) -> u32 {
    px.max(1).div_ceil(BUFFER_STEP) * BUFFER_STEP
}

fn client_px(hwnd: HWND) -> (u32, u32) {
    let mut r = RECT::default();
    unsafe { _ = GetClientRect(hwnd, &mut r) };
    ((r.right - r.left).max(0) as u32, (r.bottom - r.top).max(0) as u32)
}

fn set_dark_title(hwnd: HWND, light: bool) {
    let dark = BOOL::from(!light);
    unsafe { _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const BOOL as _, size_of::<BOOL>() as u32) };
}

impl SettingsWindow {
    fn create(app: &App) -> Result<Self> {
        unsafe {
            let instance = GetModuleHandleW(None)?;
            let class = windows::core::w!("DynamicIslandSettings");
            let icon = LoadIconW(Some(instance.into()), PCWSTR(1 as _)).unwrap_or_default();
            // a second registration fails harmlessly: the class stays
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: instance.into(), lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW)?, hIcon: icon, ..Default::default() });

            // centered on the monitor under the cursor (WPF CenterScreen), at its DPI, kept inside its work area
            let mut cursor = POINT::default();
            _ = GetCursorPos(&mut cursor);
            let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTOPRIMARY);
            let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            _ = GetMonitorInfoW(monitor, &mut mi);
            let (mut dpi, mut dpi_y) = (96u32, 96u32);
            _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
            let k = dpi as f64 / 96.0;
            let work = mi.rcWork;
            let w = ((SIZE.0 * k) as i32).min(work.right - work.left);
            let h = ((SIZE.1 * k) as i32).min(work.bottom - work.top);
            let (x, y) = (work.left + (work.right - work.left - w) / 2, work.top + (work.bottom - work.top - h) / 2);
            let hwnd = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP, class, &HSTRING::from("Dynamic Island — Настройки"), WS_OVERLAPPEDWINDOW, x, y, w, h, None, None, Some(instance.into()), None)?;

            let scale = GetDpiForWindow(hwnd).max(96) as f64 / 96.0;
            let (cw, ch) = client_px(hwnd);
            let buffer = (round_up(cw), round_up(ch));
            let gfx = match Gfx::new(hwnd, buffer.0, buffer.1, scale) {
                Ok(g) => g,
                Err(e) => {
                    _ = DestroyWindow(hwnd);
                    return Err(e);
                }
            };
            let light = apps_use_light_theme(PERSONALIZE_KEY);
            set_dark_title(hwnd, light);
            let ui = Ui::new(Inputs::gather(&app.ctx), light, app.ctx.measure(), cw as f64 / scale, ch as f64 / scale, reduced_motion());
            SetTimer(Some(hwnd), POLL_TIMER, 400, None);
            let seen = (hotkey::version(), Connections::get(&app.ctx).serial());
            Ok(Self { hwnd, gfx: Some(gfx), buffer, scale, ui, last_frame: Instant::now(), seen })
        }
    }

    fn invalidate(&self) {
        unsafe { _ = InvalidateRect(Some(self.hwnd), None, false) };
    }

    /// After any change of the page: repaint, and run the frame timer while a switch or segment still moves.
    fn after_input(&mut self) {
        if std::mem::take(&mut self.ui.dirty) {
            self.invalidate();
        }
        if self.ui.animating() {
            self.last_frame = Instant::now();
            unsafe { SetTimer(Some(self.hwnd), FRAME_TIMER, 15, None) };
        }
    }

    fn paint(&mut self) {
        let Some(gfx) = &self.gfx else { return };
        let ui = &self.ui;
        let done = gfx.painter.frame(ui.palette().window, 0.0, |d| ui.paint(d)).and_then(|_| gfx.present());
        if let Err(e) = done {
            log::warn(format!("settings paint failed, recreating: {e}"));
            self.rebuild_gfx(true);
        }
    }

    /// Fits the swap chain to the client area (`force`: new DPI or a lost device) and the page to its size.
    fn rebuild_gfx(&mut self, force: bool) {
        let (cw, ch) = client_px(self.hwnd);
        if cw == 0 || ch == 0 {
            return;
        }
        if force || self.gfx.is_none() || cw > self.buffer.0 || ch > self.buffer.1 {
            self.gfx = None; // one composition target per window: drop the old one first
            self.buffer = (round_up(cw), round_up(ch));
            self.gfx = Gfx::new(self.hwnd, self.buffer.0, self.buffer.1, self.scale).map_err(|e| log::warn(format!("settings render setup failed: {e}"))).ok();
        }
        self.ui.resize(cw as f64 / self.scale, ch as f64 / self.scale);
    }

    fn refresh(&mut self, ctx: &crate::features::FeatureCtx) {
        self.seen = (hotkey::version(), Connections::get(ctx).serial());
        self.ui.set_inputs(Inputs::gather(ctx));
        self.after_input();
    }

    fn point(&self, l: LPARAM) -> (f64, f64) {
        (((l.0 & 0xFFFF) as i16) as f64 / self.scale, (((l.0 >> 16) & 0xFFFF) as i16) as f64 / self.scale)
    }

    /// One message; Some(choice) for the caller to carry out with the whole app.
    fn on_message(&mut self, ctx: &crate::features::FeatureCtx, msg: u32, w: WPARAM, l: LPARAM) -> (Option<LRESULT>, Option<page::Cmd>) {
        let done = Some(LRESULT(0));
        let mut cmd = None;
        match msg {
            WM_PAINT => {
                unsafe { _ = ValidateRect(Some(self.hwnd), None) };
                self.paint();
                return (done, None);
            }
            WM_SIZE => self.rebuild_gfx(false),
            WM_DPICHANGED => {
                self.scale = (w.0 & 0xFFFF).max(96) as f64 / 96.0;
                let r = unsafe { *(l.0 as *const RECT) };
                self.gfx = None;
                unsafe { _ = SetWindowPos(self.hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE) };
                self.rebuild_gfx(true);
                self.ui.dirty = true;
            }
            WM_MOUSEMOVE => {
                let (x, y) = self.point(l);
                self.ui.pointer_move(x, y);
            }
            WM_LBUTTONDOWN => {
                unsafe { SetCapture(self.hwnd) };
                let (x, y) = self.point(l);
                self.ui.pointer_down(x, y);
            }
            WM_LBUTTONUP => {
                unsafe { _ = ReleaseCapture() };
                let (x, y) = self.point(l);
                cmd = self.ui.pointer_up(x, y);
            }
            WM_MOUSEWHEEL => self.ui.wheel(((w.0 >> 16) & 0xFFFF) as i16 as f64),
            WM_KEYDOWN => {
                let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
                if w.0 as u32 == VK_TAB.0 as u32 && unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0 {
                    self.ui.cycle(shift); // Ctrl+Tab: the next section, as in every tabbed Windows window
                    self.after_input();
                    return (Some(LRESULT(0)), None);
                }
                let (used, c) = self.ui.key(w.0 as u32, shift);
                cmd = c;
                if !used {
                    return (None, None);
                }
            }
            WM_SETCURSOR if (l.0 & 0xFFFF) as u32 == HTCLIENT => {
                let mut p = POINT::default();
                unsafe {
                    _ = GetCursorPos(&mut p);
                    _ = ScreenToClient(self.hwnd, &mut p);
                }
                let hand = self.ui.hand_at(p.x as f64 / self.scale, p.y as f64 / self.scale);
                unsafe { SetCursor(LoadCursorW(None, if hand { IDC_HAND } else { IDC_ARROW }).ok()) };
                return (Some(LRESULT(1)), None);
            }
            WM_TIMER if w.0 == FRAME_TIMER => {
                let now = Instant::now();
                let dt = (now - self.last_frame).as_secs_f64().min(0.05);
                self.last_frame = now;
                if !self.ui.step(dt) {
                    unsafe { _ = KillTimer(Some(self.hwnd), FRAME_TIMER) };
                }
                self.invalidate();
                self.ui.dirty = false;
                return (done, None);
            }
            WM_TIMER if w.0 == POLL_TIMER => {
                // the hotkey moves 50 ms after a change, a connection after a click in the onboarding card
                let seen = (hotkey::version(), Connections::get(ctx).serial());
                if seen != self.seen || ctx.settings() != self.ui.inputs.settings {
                    self.refresh(ctx);
                }
                return (done, None);
            }
            WM_SETTINGCHANGE => {
                let light = apps_use_light_theme(PERSONALIZE_KEY);
                if light != self.ui.light {
                    self.ui.set_light(light);
                    set_dark_title(self.hwnd, light);
                }
                self.after_input();
                return (None, None);
            }
            WM_ACTIVATE => {
                if (w.0 & 0xFFFF) as u32 == WA_INACTIVE {
                    self.ui.deactivate();
                } else {
                    self.refresh(ctx); // the user may have connected an agent or plugged a monitor meanwhile
                }
                self.after_input();
                return (None, None);
            }
            WM_DISPLAYCHANGE => {
                self.refresh(ctx);
                return (None, None);
            }
            _ => return (None, None),
        }
        self.after_input();
        (done, cmd)
    }
}

fn handle(app: &mut App, hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    let win = app.settings_window.as_mut().filter(|s| s.hwnd == hwnd)?;
    match msg {
        WM_CLOSE => {
            app.settings_window = None; // closing ends only the window
            unsafe { _ = DestroyWindow(hwnd) };
            log::info("settings window closed");
            return Some(LRESULT(0));
        }
        WM_DESTROY => {
            app.settings_window = None;
            return None;
        }
        _ => {}
    }
    let (result, cmd) = win.on_message(&app.ctx, msg, w, l);
    if let Some((action, v)) = cmd {
        page::apply(&app.ctx, &win.ui.inputs, action, v);
        app.after_event(); // features, the island's size and autostart follow without a restart
        if let Some(win) = app.settings_window.as_mut() {
            win.refresh(&app.ctx);
        }
    }
    result
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_GETMINMAXINFO {
        // needs no state: also answers while the window is being created
        let k = unsafe { GetDpiForWindow(hwnd) }.max(96) as f64 / 96.0;
        let info = unsafe { &mut *(l.0 as *mut MINMAXINFO) };
        info.ptMinTrackSize = POINT { x: (MIN_SIZE.0 * k) as i32, y: (MIN_SIZE.1 * k) as i32 };
        return LRESULT(0);
    }
    // DefWindowProc runs outside `with_app`: the size/move loop inside it must still reach the app
    match with_app(|app| handle(app, hwnd, msg, w, l)) {
        Some(Some(r)) => r,
        _ => unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
}

/// Section `tab` of the window, light or dark, `width` DIP wide at 1× and as tall as the window or the section:
/// top-down BGRA pixels and the height.
fn render(light: bool, width: u32, tab: usize) -> Result<(Vec<u8>, u32)> {
    let mut ui = Ui::new(Inputs::sample(), light, Rc::new(Measure::new()), width as f64, 4000.0, true);
    ui.select(tab);
    let h = ui.content_height().max(SIZE.1).ceil();
    ui.resize(width as f64, h);
    let pixels = render_to_bitmap(width, h as u32, 1.0, |p| p.frame(ui.palette().window, 0.0, |d| ui.paint(d)))?;
    Ok((pixels, h as u32))
}

/// `--shot <png> settings[-dark][-N]`: section N (1-4, default 1) of the window off screen, as wide as it opens;
/// None for another scene.
pub fn shot(path: &Path, scene: &str) -> Option<i32> {
    let rest = scene.strip_prefix("settings")?;
    let (rest, tab) = match rest.rsplit_once('-').map(|(a, n)| (a, n.parse::<usize>())) {
        Some((a, Ok(n))) if (1..=4).contains(&n) => (a, n - 1),
        _ => (rest, 0),
    };
    let light = match rest {
        "" | "-light" => true,
        "-dark" => false,
        _ => return None,
    };
    const WIDTH: u32 = SIZE.0 as u32;
    let done = render(light, WIDTH, tab).and_then(|(px, h)| std::fs::write(path, crate::ui::shot::png(WIDTH, h, &px)).map_err(|e| error(e.to_string())));
    Some(match done {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("--shot {scene}: {e}");
            1
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::{RegDeleteTreeW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_DWORD};

    #[test]
    fn the_theme_follows_apps_use_light_theme_and_missing_means_light() {
        let root = r"Software\DynamicIsland.Tests.Rust";
        let key = format!(r"{root}\Personalize");
        let wipe = || unsafe { _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(root)) };
        wipe();
        assert!(apps_use_light_theme(&key), "missing → light");
        for (value, light) in [(0u32, false), (1, true)] {
            let set = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key.as_str()), &HSTRING::from("AppsUseLightTheme"), REG_DWORD.0, Some(&value as *const u32 as _), 4) };
            assert_eq!(set, ERROR_SUCCESS);
            assert_eq!(apps_use_light_theme(&key), light, "{value}");
        }
        wipe();
    }

    #[test]
    fn light_and_dark_pages_render_with_their_window_and_card_colors() {
        for (light, p) in [(true, &page::LIGHT), (false, &page::DARK)] {
            let (px, h) = render(light, 760, 0).unwrap();
            assert!(h >= 640, "the window's height: {h}");
            let at = |x: usize, y: usize| {
                let i = (y * 760 + x) * 4;
                (px[i + 2], px[i + 1], px[i])
            };
            let rgb = |c: crate::ui::render::Rgba| ((c.0 * 255.0).round() as u8, (c.1 * 255.0).round() as u8, (c.2 * 255.0).round() as u8);
            assert_eq!(at(2, 2), rgb(p.window), "window background");
            assert_eq!(at(page::SIDE as usize + 12, 600), rgb(p.sheet), "on the sheet, below the card");
            assert_eq!(at(page::SIDE as usize + 40, 120), rgb(p.card), "inside the section's card");
        }
    }
}
