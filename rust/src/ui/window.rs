//! The island window (C# `IslandWindow` plumbing): one transparent topmost no-activate popup on the chosen monitor,
//! frames only while something moves, cursor polling for hover and click-through, input routed to features,
//! fullscreen hiding and tucking, keyboard focus mode, file drops. What is drawn lives in `ui::stage`.

use super::droptarget::DropTarget;
use super::render::{Gfx, Point, Rgba};
use super::stage::{reduced_motion, tuck_probe_half_width, Stage, TUCK_PROBE_H};
use crate::app::settings::AppSettings;
use crate::app::{log, with_app};
use crate::features::{guard, Area, FeatureCtx, Key, Pointer, PointerKind, Registry};
use crate::island::layout::{WINDOW_H, WINDOW_W};
use crate::island::{IslandMode, Kind};
use crate::platform::foreground::{self, Watcher, WM_FOREGROUND, WM_FOREGROUND_MOVED};
use crate::platform::monitors::{self, MonitorInfo};
use std::path::PathBuf;
use std::time::Instant;
use windows::core::{w, Result};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, ReleaseCapture, SetCapture, VK_CONTROL, VK_ESCAPE, VK_MENU, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::*;

const CLEAR: Rgba = (0.0, 0.0, 0.0, 0.0);

const FRAME_TIMER: usize = 1;
const CURSOR_TIMER: usize = 2;
/// While hidden by fullscreen: leaving it doesn't always change the foreground (window closed → nothing active).
const FULLSCREEN_POLL: usize = 3;
const LOCATION_DEBOUNCE: usize = 4;

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        // ponytail: right click quits until the tray menu (task 08) exists
        WM_RBUTTONUP => {
            with_app(|app| app.quit());
            return LRESULT(0);
        }
        // Alt+F4 in focus mode must not end the program: only `App::quit` does
        WM_CLOSE => return LRESULT(0),
        WM_DESTROY => {
            PostQuitMessage(0);
            return LRESULT(0);
        }
        _ => {}
    }
    match with_app(|app| app.dispatch(msg, w, l)) {
        Some(Some(r)) => r,
        _ if msg == WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
}

fn mods() -> (bool, bool, bool) {
    let down = |vk: u16| unsafe { GetKeyState(vk as i32) } < 0;
    (down(VK_CONTROL.0), down(VK_SHIFT.0), down(VK_MENU.0))
}

pub struct Island {
    hwnd: HWND,
    gfx: Option<Gfx>,
    monitor: MonitorInfo,
    /// Window top-left in physical pixels.
    origin_px: (i32, i32),
    stage: Stage,
    period: u32,
    last_frame: Instant,
    click_through: bool,
    shown: bool,
    started: Instant,
    captured: Option<(Kind, Area)>,
    over: Option<(Kind, Area, Point)>,
    wants_frames: bool,
    dirty: bool,
    hide_in_fullscreen: bool,
    tuck_over_windows: bool,
    monitor_name: Option<String>,
    watcher: Option<Watcher>,
    _drop: Option<DropTarget>,
    /// The feature holding the keyboard (focus mode) and the window to give it back to.
    focus: Option<Kind>,
    previous_foreground: HWND,
    /// The feature that took the file drag in progress.
    drag: Option<Kind>,
    high_surrogate: Option<u16>,
}

impl Island {
    pub fn create(ctx: &FeatureCtx) -> Result<Self> {
        unsafe {
            _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            if let Err(e) = OleInitialize(None) {
                log::warn(format!("OleInitialize failed, no file drops: {e}"));
            }
            let instance = GetModuleHandleW(None)?;
            let class = w!("DynamicIslandRust");
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: instance.into(), lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() });
            let settings = ctx.settings();
            let monitor = monitors::resolve(settings.monitor_device_name.as_deref());
            let (x, y, w, h) = placement(&monitor);
            let hwnd = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                class,
                w!("Dynamic Island"),
                WS_POPUP,
                x,
                y,
                w,
                h,
                None,
                None,
                Some(instance.into()),
                None,
            )?;
            // WS_EX_TRANSPARENT lets clicks through only together with WS_EX_LAYERED; fully opaque, DComp draws the pixels
            SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
            let gfx = Gfx::new(hwnd, w as u32, h as u32, monitor.scale)?;
            log::info(format!("island window {w}x{h} px at scale {} on {}", monitor.scale, monitor.device_name));
            let island = Self {
                hwnd,
                gfx: Some(gfx),
                origin_px: (x, y),
                monitor_name: settings.monitor_device_name.clone(),
                monitor,
                stage: Stage::new(reduced_motion()),
                period: 0,
                last_frame: Instant::now(),
                click_through: true,
                shown: false,
                started: Instant::now(),
                captured: None,
                over: None,
                wants_frames: false,
                dirty: true,
                hide_in_fullscreen: settings.hide_in_fullscreen,
                tuck_over_windows: settings.tuck_over_windows,
                watcher: Some(Watcher::new(hwnd)),
                _drop: DropTarget::register(hwnd),
                focus: None,
                previous_foreground: HWND::default(),
                drag: None,
                high_surrogate: None,
            };
            SetTimer(Some(hwnd), CURSOR_TIMER, 50, None);
            Ok(island)
        }
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn apply_settings(&mut self, s: &AppSettings) {
        self.stage.set_idle_style(s.idle_style);
        self.hide_in_fullscreen = s.hide_in_fullscreen;
        self.tuck_over_windows = s.tuck_over_windows;
        if s.monitor_device_name != self.monitor_name {
            self.monitor_name = s.monitor_device_name.clone();
            self.move_to_monitor();
        }
        self.evaluate_fullscreen();
    }

    pub fn set_hidden_by_user(&mut self, hidden: bool) {
        self.stage.set_hidden_by_user(hidden);
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Re-reads the monitor (setting, DPI, displays changed), moves and resizes the window to it.
    fn move_to_monitor(&mut self) {
        self.monitor = monitors::resolve(self.monitor_name.as_deref());
        let (x, y, w, h) = placement(&self.monitor);
        self.origin_px = (x, y);
        unsafe { _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE) };
        // a new size or DPI: a new swap chain
        self.gfx = None;
        self.gfx = Gfx::new(self.hwnd, w as u32, h as u32, self.monitor.scale).map_err(|e| log::warn(format!("render setup failed: {e}"))).ok();
        self.dirty = true;
        log::info(format!("island on {} ({}x{} px, scale {})", self.monitor.device_name, w, h, self.monitor.scale));
    }

    /// Fullscreen app on our monitor → hide; a window reaching under the island → tuck.
    fn evaluate_fullscreen(&mut self) {
        let hidden = self.hide_in_fullscreen && foreground::is_fullscreen(self.hwnd, self.monitor.bounds);
        if self.stage.set_hidden_by_fullscreen(hidden) {
            log::info(format!("island hidden by fullscreen: {hidden}"));
            unsafe {
                if hidden {
                    SetTimer(Some(self.hwnd), FULLSCREEN_POLL, 1000, None);
                } else {
                    _ = KillTimer(Some(self.hwnd), FULLSCREEN_POLL);
                }
            }
        }
        let scale = self.monitor.scale;
        let tucked = self.tuck_over_windows && foreground::is_under_island(self.hwnd, self.monitor.bounds, (tuck_probe_half_width() * scale) as i32, (TUCK_PROBE_H * scale) as i32);
        self.stage.set_tucked(tucked);
    }

    fn schedule(&mut self) {
        let period = if self.stage.animating(Instant::now()) {
            15
        } else if self.wants_frames {
            33
        } else {
            0
        };
        if period == self.period {
            return;
        }
        if self.period == 0 {
            self.last_frame = Instant::now();
        }
        self.period = period;
        unsafe {
            if period == 0 {
                _ = KillTimer(Some(self.hwnd), FRAME_TIMER);
            } else {
                SetTimer(Some(self.hwnd), FRAME_TIMER, period, None);
            }
        }
    }

    /// Catches up with the hub and the features after any event; draws only when something changed.
    pub fn sync(&mut self, reg: &mut Registry, ctx: &FeatureCtx) {
        let now = Instant::now();
        self.sync_focus(reg, now);
        let redraw = ctx.hub().take_redraw();
        let pin = self.focus.is_some() || self.drag.is_some();
        let changed = self.stage.sync(reg, ctx, pin, now);
        ctx.set_visual(self.stage.visual());
        if !self.shown && !self.stage.wants_hidden() {
            self.shown = true;
            unsafe { _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE) };
            foreground::reassert_topmost(self.hwnd);
        }
        if changed || redraw || std::mem::take(&mut self.dirty) {
            self.draw(reg);
        }
        self.schedule();
    }

    fn draw(&mut self, reg: &mut Registry) {
        let now = Instant::now();
        let Some(gfx) = &self.gfx else { return self.recreate_device() };
        let stage = &mut self.stage;
        let drawn = gfx.painter.frame(CLEAR, self.started.elapsed().as_secs_f64(), |d| stage.paint(d, reg, now)).and_then(|_| gfx.present());
        if let Err(e) = drawn {
            // a lost device (driver update, GPU reset, sleep) must not leave the island dead
            log::warn(format!("render failed, recreating the device: {e}"));
            self.recreate_device();
        }
    }

    fn recreate_device(&mut self) {
        let (_, _, w, h) = placement(&self.monitor);
        self.gfx = None;
        self.gfx = Gfx::new(self.hwnd, w as u32, h as u32, self.monitor.scale).ok();
        self.dirty = true;
    }

    fn tick_features(reg: &mut Registry, now: Instant) -> bool {
        let mut any = false;
        for f in reg.active() {
            any |= guard("tick", || f.tick(now)).unwrap_or(false);
        }
        any
    }

    fn on_frame(&mut self, reg: &mut Registry) {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f64().min(1.0 / 30.0);
        self.last_frame = now;
        let moving = self.stage.step(dt, now);
        self.wants_frames = Self::tick_features(reg, now);
        self.draw(reg);
        if !moving && self.stage.wants_hidden() && self.shown {
            // nothing left to draw: get out of the way of fullscreen apps
            self.shown = false;
            unsafe { _ = ShowWindow(self.hwnd, SW_HIDE) };
        }
        self.schedule();
    }

    fn cursor_dip(&self) -> Option<(f64, f64)> {
        let mut p = POINT::default();
        unsafe { GetCursorPos(&mut p) }.ok()?;
        let s = self.monitor.scale;
        Some(((p.x - self.origin_px.0) as f64 / s, (p.y - self.origin_px.1) as f64 / s))
    }

    fn on_cursor(&mut self, reg: &mut Registry, ctx: &FeatureCtx) {
        let now = Instant::now();
        if let Some((x, y)) = self.cursor_dip().filter(|_| self.shown) {
            let inside = self.stage.hit(x, y);
            self.set_click_through(!inside);
            let area = if inside { self.stage.area_at(x, y) } else { None };
            self.track_over(area, reg);
            let hot = self.stage.tab_at(x, y);
            if hot != self.stage.hot_tab {
                self.stage.hot_tab = hot;
                self.dirty = true;
            }
            if self.stage.on_cursor(x, y, reg, ctx, now) {
                self.dirty = true;
            }
        }
        if ctx.hub().tick(now) {
            self.dirty = true;
        }
        if Self::tick_features(reg, now) {
            self.wants_frames = true;
            self.dirty = true;
        }
    }

    /// Move / Leave for the feature under the cursor.
    fn track_over(&mut self, now: Option<(Kind, Area, Point)>, reg: &mut Registry) {
        if let Some((kind, area, pos)) = self.over {
            if now.map(|n| (n.0, n.1)) != Some((kind, area)) {
                Self::send(reg, kind, area, PointerKind::Leave, pos);
                self.dirty = true;
            }
        }
        if let Some((kind, area, pos)) = now {
            if self.over.map(|o| o.2) != Some(pos) && self.captured.is_none() {
                Self::send(reg, kind, area, PointerKind::Move, pos);
                self.dirty = true;
            }
        }
        self.over = now;
    }

    /// A window with no redirection bitmap catches clicks even where it is transparent, so it opts out while the
    /// cursor is off the island — except while a feature holds the mouse, the keyboard or a file drag.
    fn set_click_through(&mut self, on: bool) {
        if on == self.click_through || (on && (self.captured.is_some() || self.drag.is_some())) {
            return;
        }
        self.click_through = on;
        unsafe {
            let ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let bit = WS_EX_TRANSPARENT.0 as isize;
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, if on { ex | bit } else { ex & !bit });
        }
    }

    // ───────────────────────────── keyboard focus mode ─────────────────────────────

    /// A feature wants the keyboard (chat input) → drop NOACTIVATE and activate; it stops wanting → give it back.
    fn sync_focus(&mut self, reg: &mut Registry, now: Instant) {
        let want = reg.focus_wanted();
        if want == self.focus {
            return;
        }
        match want {
            Some(kind) => {
                if self.focus.is_none() {
                    let fg = unsafe { GetForegroundWindow() };
                    self.previous_foreground = if fg != self.hwnd { fg } else { HWND::default() };
                }
                self.focus = Some(kind);
                if self.stage.visual().mode != IslandMode::Expanded || self.stage.visual().content != Some(kind) {
                    self.stage.expand_to(kind, now);
                }
                self.set_activatable(true);
                self.set_click_through(false);
                if !unsafe { SetForegroundWindow(self.hwnd) }.as_bool() {
                    // the foreground lock refused: no keyboard is coming, so don't pretend to hold it
                    log::warn("focus mode: SetForegroundWindow refused");
                    self.blur(reg, false);
                }
            }
            None => self.leave_focus(true),
        }
    }

    fn leave_focus(&mut self, restore: bool) {
        if self.focus.take().is_none() {
            return;
        }
        self.set_activatable(false);
        let prev = std::mem::take(&mut self.previous_foreground);
        if restore && !prev.is_invalid() && unsafe { GetForegroundWindow() } == self.hwnd {
            unsafe { _ = SetForegroundWindow(prev) };
        }
    }

    fn set_activatable(&self, on: bool) {
        unsafe {
            let ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let bit = WS_EX_NOACTIVATE.0 as isize;
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, if on { ex & !bit } else { ex | bit });
        }
    }

    /// The window lost the keyboard by itself: the feature stops wanting it.
    fn blur(&mut self, reg: &mut Registry, restore: bool) {
        if let Some(f) = self.focus.and_then(|k| reg.get(k)) {
            guard("blur", || f.on_blur());
        }
        self.leave_focus(restore);
    }

    fn on_key(&mut self, key: Key, reg: &mut Registry) -> bool {
        let Some(f) = self.focus.and_then(|k| reg.get(k)) else { return false };
        let handled = guard("key", || f.on_key(&key)).unwrap_or(false);
        self.dirty = true;
        if !handled && matches!(key, Key::Down { vk, .. } if vk == VK_ESCAPE.0) {
            self.blur(reg, true);
            self.stage.collapse();
            return true;
        }
        handled
    }

    // ───────────────────────────── file drag ─────────────────────────────

    /// A file drag entered: the first feature that takes it gets its page opened and kept open.
    pub fn drag_enter(&mut self, reg: &mut Registry) -> bool {
        if self.drag.is_some() {
            return true;
        }
        let Some(kind) = reg.drag_enter() else { return false };
        self.drag = Some(kind);
        self.set_click_through(false);
        self.stage.expand_to(kind, Instant::now());
        true
    }

    /// The drag left (`files` empty) or dropped: the feature that took it gets the files. True if taken.
    pub fn drag_end(&mut self, reg: &mut Registry, files: &[PathBuf]) -> bool {
        let Some(f) = self.drag.take().and_then(|k| reg.get(k)) else { return false };
        guard("drag", || f.on_drag(false));
        self.dirty = true;
        !files.is_empty() && guard("drop", || f.on_drop(files)).unwrap_or(false)
    }

    // ───────────────────────────── mouse ─────────────────────────────

    fn send(reg: &mut Registry, kind: Kind, area: Area, kind_of: PointerKind, pos: Point) -> bool {
        reg.get(kind).and_then(|f| guard("pointer", || f.on_pointer(&Pointer { kind: kind_of, pos }, area))).unwrap_or(false)
    }

    fn on_down(&mut self, x: f64, y: f64, reg: &mut Registry) {
        if let Some((kind, area, pos)) = self.stage.area_at(x, y) {
            self.dirty = true;
            if Self::send(reg, kind, area, PointerKind::Down, pos) {
                self.captured = Some((kind, area));
                unsafe { SetCapture(self.hwnd) };
            }
        }
    }

    fn on_up(&mut self, x: f64, y: f64, reg: &mut Registry, ctx: &FeatureCtx) {
        let now = Instant::now();
        self.dirty = true;
        if let Some((kind, area)) = self.captured.take() {
            Self::send(reg, kind, area, PointerKind::Up, self.stage.local(area, x, y));
            unsafe { _ = ReleaseCapture() };
            return;
        }
        if let Some(kind) = self.stage.bubble_at(x, y) {
            self.stage.expand_to(kind, now);
            return;
        }
        if let Some(kind) = self.stage.tab_at(x, y) {
            self.stage.select(kind);
            return;
        }
        let handled = self.stage.area_at(x, y).is_some_and(|(kind, area, pos)| Self::send(reg, kind, area, PointerKind::Up, pos));
        if !handled && self.stage.shape_contains(x, y) {
            self.stage.press(reg, ctx, now);
        }
    }

    fn on_move(&mut self, x: f64, y: f64, reg: &mut Registry) {
        if let Some((kind, area)) = self.captured {
            Self::send(reg, kind, area, PointerKind::Move, self.stage.local(area, x, y));
            self.dirty = true;
        }
    }

    fn on_wheel(&mut self, delta: f64, reg: &mut Registry) {
        let Some((x, y)) = self.cursor_dip() else { return };
        if let Some((kind, area, pos)) = self.stage.area_at(x, y) {
            Self::send(reg, kind, area, PointerKind::Wheel(delta), pos);
            self.dirty = true;
        }
    }

    /// The window messages the island handles; None = default processing.
    pub fn handle(&mut self, msg: u32, w: WPARAM, l: LPARAM, reg: &mut Registry, ctx: &FeatureCtx) -> Option<LRESULT> {
        let s = self.monitor.scale;
        let xy = || ((l.0 & 0xFFFF) as i16 as f64 / s, (l.0 >> 16 & 0xFFFF) as i16 as f64 / s);
        match msg {
            WM_TIMER => match w.0 {
                FRAME_TIMER => self.on_frame(reg),
                CURSOR_TIMER => self.on_cursor(reg, ctx),
                FULLSCREEN_POLL => self.evaluate_fullscreen(),
                LOCATION_DEBOUNCE => {
                    unsafe { _ = KillTimer(Some(self.hwnd), LOCATION_DEBOUNCE) };
                    self.evaluate_fullscreen();
                }
                _ => return None,
            },
            WM_FOREGROUND => {
                if let Some(watcher) = &mut self.watcher {
                    watcher.follow(HWND(w.0 as *mut _));
                }
                foreground::reassert_topmost(self.hwnd);
                self.evaluate_fullscreen();
            }
            WM_FOREGROUND_MOVED => unsafe {
                SetTimer(Some(self.hwnd), LOCATION_DEBOUNCE, 150, None);
            },
            WM_DPICHANGED | WM_DISPLAYCHANGE => {
                self.move_to_monitor();
                self.evaluate_fullscreen();
            }
            WM_MOUSEACTIVATE => return Some(LRESULT(if self.focus.is_some() { MA_ACTIVATE } else { MA_NOACTIVATE } as isize)),
            WM_ACTIVATE => {
                if (w.0 & 0xFFFF) as u32 == WA_INACTIVE {
                    self.blur(reg, false); // the user clicked another window
                }
                return None;
            }
            WM_LBUTTONDOWN => {
                let (x, y) = xy();
                self.on_down(x, y, reg);
            }
            WM_LBUTTONUP => {
                let (x, y) = xy();
                self.on_up(x, y, reg, ctx);
            }
            WM_MOUSEMOVE => {
                let (x, y) = xy();
                self.on_move(x, y, reg);
            }
            WM_MOUSEWHEEL => self.on_wheel((w.0 >> 16 & 0xFFFF) as i16 as f64, reg),
            WM_CAPTURECHANGED => {
                if let Some((kind, area)) = self.captured.take() {
                    Self::send(reg, kind, area, PointerKind::Leave, Point::default());
                }
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let (ctrl, shift, alt) = mods();
                if !self.on_key(Key::Down { vk: w.0 as u16, ctrl, shift, alt }, reg) {
                    return None;
                }
            }
            WM_CHAR => {
                let unit = w.0 as u16;
                let c = if (0xD800..0xDC00).contains(&unit) {
                    self.high_surrogate = Some(unit);
                    None
                } else {
                    let units = self.high_surrogate.take().map_or(vec![unit], |hi| vec![hi, unit]);
                    char::decode_utf16(units).next().and_then(|c| c.ok())
                };
                // control characters (Enter, Backspace, Tab, Esc, Ctrl+letters) already came as Key::Down
                if let Some(c) = c.filter(|c| !c.is_control()) {
                    self.on_key(Key::Char(c), reg);
                }
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

/// Window rectangle in physical pixels: top edge at the monitor top (the shape floats `TOP_GAP` lower), centered,
/// `WINDOW_W × WINDOW_H` DIP at the monitor's scale.
fn placement(m: &MonitorInfo) -> (i32, i32, i32, i32) {
    let (w, h) = ((WINDOW_W * m.scale).round() as i32, (WINDOW_H * m.scale).round() as i32);
    let b = m.bounds;
    (b.left + (b.right - b.left - w) / 2, b.top, w, h)
}
