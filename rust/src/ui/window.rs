//! The island window (C# `IslandWindow` plumbing): one transparent topmost no-activate popup on the chosen monitor,
//! frames only while something moves (in step with the compositor), cursor polling for hover and click-through, input routed to features,
//! fullscreen hiding and tucking, keyboard focus mode, file drops. What is drawn lives in `ui::stage`.

use super::droptarget::DropTarget;
use super::render::{Gfx, Point, Rgba};
use super::stage::{reduced_motion, tuck_probe_half_width, Stage, TUCK_PROBE_H};
use crate::app::settings::AppSettings;
use crate::app::ui_thread::WM_JOBS;
use crate::app::{log, with_app};
use crate::features::{guard, Area, FeatureCtx, Key, Pointer, PointerKind, Registry};
use crate::island::layout::{self, TOP_GAP};
use crate::island::{IslandMode, Kind};
use crate::platform::foreground::{self, Watcher, WM_FOREGROUND, WM_FOREGROUND_MOVED};
use crate::platform::monitors::{self, MonitorInfo};
use std::cell::Cell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::{self, Thread};
use std::time::{Duration, Instant};
use windows::core::{w, Result};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, ReleaseCapture, SetCapture, VK_CONTROL, VK_ESCAPE, VK_MENU, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::*;

const CLEAR: Rgba = (0.0, 0.0, 0.0, 0.0);

/// Feature loops (spinners, equalizers) with the island at rest: ~30 frames a second is plenty.
const FRAME_TIMER: usize = 1;
const CURSOR_TIMER: usize = 2;
/// While hidden by fullscreen: leaving it doesn't always change the foreground (window closed → nothing active).
const FULLSCREEN_POLL: usize = 3;
const LOCATION_DEBOUNCE: usize = 4;
/// Re-posts the wake-ups the app missed while busy (see `Missed`).
const RETRY_TIMER: usize = 5;
/// A compositor frame went by (posted by the pacer thread).
const WM_VSYNC: u32 = WM_APP + 10;

/// Wake-ups that came while the app was busy — a modal loop inside a feature call (`SHDoDragDrop` in `on_pointer`) —
/// and went to `DefWindowProc`. Lost, a WM_VSYNC would leave the pacer's `pending` set (no frames ever again) and a
/// WM_JOBS would leave the jobs in the channel until the next post; so they are posted again once the app is free.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Missed {
    vsync: bool,
    jobs: bool,
}

impl Missed {
    /// The busy app could not take `msg`: true = it is a wake-up to post again later.
    fn note(&mut self, msg: u32) -> bool {
        match msg {
            WM_VSYNC => self.vsync = true,
            WM_JOBS => self.jobs = true,
            _ => return false,
        }
        true
    }

    /// What to post now that the app is free.
    fn messages(self) -> Vec<u32> {
        [(self.vsync, WM_VSYNC), (self.jobs, WM_JOBS)].into_iter().filter_map(|(missed, msg)| missed.then_some(msg)).collect()
    }
}

thread_local! { static MISSED: Cell<Missed> = Cell::new(Missed::default()); }

/// While the island animates, wakes the UI thread once per compositor frame: `DwmFlush` returns after each DWM
/// composition pass, so frames are drawn in step with the screen instead of on a timer that drifts against it.
/// At rest the thread sleeps and no frames are drawn.
struct Pacer {
    active: Arc<AtomicBool>,
    /// A WM_VSYNC is in the queue: don't pile up more while the UI thread is busy.
    pending: Arc<AtomicBool>,
    /// When the last frame went by, ns after `base`.
    stamp: Arc<AtomicU64>,
    base: Instant,
    thread: Thread,
}

impl Pacer {
    fn start(hwnd: HWND) -> Self {
        let (active, pending, stamp, base) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(0)), Instant::now());
        let (a, p, st, raw) = (active.clone(), pending.clone(), stamp.clone(), hwnd.0 as isize);
        let thread = thread::Builder::new()
            .name("vsync".into())
            .spawn(move || loop {
                if !a.load(Ordering::Acquire) {
                    thread::park();
                    continue;
                }
                let t = Instant::now();
                // DWM idle (nothing presented yet) or composition off: don't spin, wait about a frame
                if unsafe { DwmFlush() }.is_err() || t.elapsed() < Duration::from_micros(500) {
                    thread::sleep(Duration::from_millis(8));
                }
                st.store(base.elapsed().as_nanos() as u64, Ordering::Release);
                if !p.swap(true, Ordering::AcqRel) && unsafe { PostMessageW(Some(HWND(raw as *mut _)), WM_VSYNC, WPARAM(0), LPARAM(0)) }.is_err() {
                    p.store(false, Ordering::Release);
                }
            })
            .expect("vsync thread")
            .thread()
            .clone();
        Self { active, pending, stamp, base, thread }
    }

    fn run(&self, on: bool) {
        if self.active.swap(on, Ordering::AcqRel) != on && on {
            self.thread.unpark();
        }
    }

    /// The frame being handled: clears the queue flag, returns its time.
    fn take(&self) -> Instant {
        self.pending.store(false, Ordering::Release);
        self.base + Duration::from_nanos(self.stamp.load(Ordering::Acquire))
    }
}

/// Debug builds: frames per second of each animation, in the log.
#[derive(Default)]
struct FrameCount {
    first: Option<Instant>,
    last: Option<Instant>,
    frames: u32,
}

impl FrameCount {
    fn frame(&mut self, at: Instant) {
        self.first.get_or_insert(at);
        self.last = Some(at);
        self.frames += 1;
    }

    fn report(&mut self) {
        if let (Some(a), Some(b)) = (self.first, self.last) {
            let secs = (b - a).as_secs_f64();
            if self.frames > 2 && secs > 0.0 {
                log::info(format!("animation: {} frames in {:.0} ms = {:.1} fps", self.frames, secs * 1000.0, (self.frames - 1) as f64 / secs));
            }
        }
        *self = Self::default();
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        // as in C#: a right click on the island does nothing — the menu is the tray icon's
        WM_RBUTTONUP => return LRESULT(0),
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
        // the app is busy in a modal loop: try again every 50 ms (the loop pumps timers) until it is free
        None if MISSED.with(|m| {
            let mut missed = m.get();
            let retry = missed.note(msg);
            m.set(missed);
            retry
        }) =>
        {
            unsafe { SetTimer(Some(hwnd), RETRY_TIMER, 50, None) };
            LRESULT(0)
        }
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
    /// `islandScale`: a unit of the island is this many DIP.
    scale: f64,
    pacer: Pacer,
    frames: FrameCount,
    /// 0 = no frames, 1 = compositor frames (animating), else the feature timer period in ms.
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
            let scale = layout::clamp_scale(settings.island_scale);
            let (x, y, w, h) = placement(&monitor, scale);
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
            let gfx = Gfx::new(hwnd, w as u32, h as u32, monitor.scale * scale)?;
            log::info(format!("island window {w}x{h} px at scale {} × {scale} on {}", monitor.scale, monitor.device_name));
            let mut stage = Stage::new(reduced_motion());
            stage.set_scale(scale);
            stage.set_shape(settings.island_shape);
            let island = Self {
                hwnd,
                gfx: Some(gfx),
                origin_px: (x, y),
                monitor_name: settings.monitor_device_name.clone(),
                monitor,
                stage,
                scale,
                pacer: Pacer::start(hwnd),
                frames: FrameCount::default(),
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
        self.dirty |= self.stage.set_shape(s.island_shape);
        self.hide_in_fullscreen = s.hide_in_fullscreen;
        self.tuck_over_windows = s.tuck_over_windows;
        let scale = layout::clamp_scale(s.island_scale);
        let rescaled = self.stage.set_scale(scale);
        if s.monitor_device_name != self.monitor_name || rescaled {
            // a new size: the window and its swap chain are rebuilt at once
            self.scale = scale;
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
        let (x, y, w, h) = placement(&self.monitor, self.scale);
        self.origin_px = (x, y);
        unsafe { _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE) };
        // a new size or DPI: a new swap chain
        self.gfx = None;
        self.gfx = Gfx::new(self.hwnd, w as u32, h as u32, self.px_per_unit()).map_err(|e| log::warn(format!("render setup failed: {e}"))).ok();
        self.dirty = true;
        log::info(format!("island on {} ({}x{} px, scale {} × {})", self.monitor.device_name, w, h, self.monitor.scale, self.scale));
    }

    /// Physical pixels per island unit.
    fn px_per_unit(&self) -> f64 {
        self.monitor.scale * self.scale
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
        // the gap stays TOP_GAP DIP (none for the «монобровь»), the compact below it grows with the island
        let unit = self.px_per_unit();
        let probe_h = (self.stage.rest_gap() + TUCK_PROBE_H - TOP_GAP) * unit;
        let tucked = self.tuck_over_windows && foreground::is_under_island(self.hwnd, self.monitor.bounds, (tuck_probe_half_width() * unit) as i32, probe_h as i32);
        self.stage.set_tucked(tucked);
    }

    fn schedule(&mut self) {
        let period = if self.stage.animating(Instant::now()) {
            1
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
        if self.period == 1 && cfg!(debug_assertions) {
            self.frames.report();
        }
        self.period = period;
        self.pacer.run(period == 1);
        unsafe {
            if period <= 1 {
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
        let (_, _, w, h) = placement(&self.monitor, self.scale);
        self.gfx = None;
        self.gfx = Gfx::new(self.hwnd, w as u32, h as u32, self.px_per_unit()).ok();
        self.dirty = true;
    }

    fn tick_features(reg: &mut Registry, now: Instant) -> bool {
        let mut any = false;
        for f in reg.active() {
            any |= guard("tick", || f.tick(now)).unwrap_or(false);
        }
        any
    }

    /// `at`: when the compositor frame went by (vsync) or now (feature timer). Springs advance by whole frames,
    /// so the motion is even even when the message comes a little late.
    fn on_frame(&mut self, reg: &mut Registry, at: Instant) {
        let now = Instant::now();
        let dt = at.saturating_duration_since(self.last_frame).as_secs_f64().min(1.0 / 30.0);
        self.last_frame = at.max(self.last_frame);
        if self.period == 1 && cfg!(debug_assertions) {
            self.frames.frame(at);
        }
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
        let s = self.px_per_unit();
        Some(((p.x - self.origin_px.0) as f64 / s, (p.y - self.origin_px.1) as f64 / s))
    }

    fn on_cursor(&mut self, reg: &mut Registry, ctx: &FeatureCtx) {
        let now = Instant::now();
        if let Some((x, y)) = self.cursor_dip().filter(|_| self.shown) {
            let inside = self.stage.hit(x, y);
            self.set_click_through(!inside);
            let area = if inside { self.stage.area_at(x, y) } else { None };
            self.track_over(area, reg);
            let hot = (self.stage.tab_at(x, y), self.stage.gear_at(x, y));
            if hot != (self.stage.hot_tab, self.stage.hot_gear) {
                (self.stage.hot_tab, self.stage.hot_gear) = hot;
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
        if self.stage.gear_at(x, y) {
            self.stage.collapse(); // out of the way of the settings window
            ctx.post(Box::new(|app| app.open_settings()));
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
        let s = self.px_per_unit();
        let xy = || ((l.0 & 0xFFFF) as i16 as f64 / s, (l.0 >> 16 & 0xFFFF) as i16 as f64 / s);
        match msg {
            WM_TIMER => match w.0 {
                FRAME_TIMER => self.on_frame(reg, Instant::now()),
                CURSOR_TIMER => self.on_cursor(reg, ctx),
                FULLSCREEN_POLL => self.evaluate_fullscreen(),
                LOCATION_DEBOUNCE => {
                    unsafe { _ = KillTimer(Some(self.hwnd), LOCATION_DEBOUNCE) };
                    self.evaluate_fullscreen();
                }
                RETRY_TIMER => unsafe {
                    _ = KillTimer(Some(self.hwnd), RETRY_TIMER);
                    for m in MISSED.take().messages() {
                        _ = PostMessageW(Some(self.hwnd), m, WPARAM(0), LPARAM(0));
                    }
                },
                _ => return None,
            },
            WM_VSYNC => {
                let at = self.pacer.take();
                if self.period == 1 {
                    self.on_frame(reg, at);
                }
            }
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
/// `layout::window(scale)` DIP at the monitor's scale.
fn placement(m: &MonitorInfo, scale: f64) -> (i32, i32, i32, i32) {
    let (w, h) = layout::window(scale);
    let (w, h) = ((w * m.scale).round() as i32, (h * m.scale).round() as i32);
    let b = m.bounds;
    (b.left + (b.right - b.left - w) / 2, b.top, w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wake_ups_lost_to_a_modal_loop_are_posted_again_once() {
        let mut m = Missed::default();
        assert!(!m.note(WM_TIMER), "the timers keep firing by themselves");
        assert!(!m.note(WM_MOUSEMOVE));
        assert_eq!(m.messages(), Vec::<u32>::new(), "nothing missed, nothing posted");
        // the drag loop runs: the pacer's frame and a worker's jobs come and go to DefWindowProc, some twice
        for msg in [WM_VSYNC, WM_JOBS, WM_VSYNC] {
            assert!(m.note(msg));
        }
        assert_eq!(m.messages(), [WM_VSYNC, WM_JOBS], "one of each: WM_VSYNC clears the pacer's pending, WM_JOBS drains");
        let mut only_jobs = Missed::default();
        only_jobs.note(WM_JOBS);
        assert_eq!(only_jobs.messages(), [WM_JOBS]);
    }
}
