//! The island window: one transparent topmost no-activate popup, springs, hover, timers, input routed to features.
//! Task 02 replaces the notch with the floating capsule, adds the bubble, tucking, monitors and drag and drop.

use super::render::{Draw, Font, Gfx, Point, Rect, Rgba};
use super::widgets::{BLACK, BUTTON_FILL, SECONDARY, WHITE};
use crate::app::settings::AppSettings;
use crate::app::{log, with_app};
use crate::features::{guard, Area, FeatureCtx, Key, Pointer, PointerKind, Registry};
use crate::island::layout::{IslandSize, HOVER_MARGIN, IDLE_PILL, SHOULDER_RADIUS, WINDOW_H, WINDOW_W};
use crate::island::motion::{HoverDwell, Spring};
use crate::island::peek::PeekRequest;
use crate::island::presenter::{compute, IslandVisual, PresenterInput};
use crate::island::shape::outline;
use crate::island::{IslandMode, Kind};
use crate::platform::{foreground, monitors};
use std::time::Instant;
use windows::core::{w, Result};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, ReleaseCapture, SetCapture, VK_CONTROL, VK_MENU, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const PAGE_PADDING: f64 = 20.0;
const TAB_Y: f64 = 12.0;
const TAB_H: f64 = 30.0;
/// Top of the page area, under the tab strip.
pub const CONTENT_TOP: f64 = 52.0;
/// Everything around the page content: tab strip above, padding below.
pub const PAGE_CHROME: f64 = CONTENT_TOP + PAGE_PADDING;
const CLEAR: Rgba = (0.0, 0.0, 0.0, 0.0);

const FRAME_TIMER: usize = 1;
const CURSOR_TIMER: usize = 2;
const SLOW_TIMER: usize = 3;

/// Paints the island for `visual` (shared by the window and `--shot`); returns the tab rectangles for clicks.
pub fn paint(d: &mut Draw, shape: IslandSize, visual: &IslandVisual, alpha: f32, peek: Option<&PeekRequest>, reg: &mut Registry) -> Vec<(Kind, Rect)> {
    let mut tabs = Vec::new();
    let Some(o) = outline(shape, WINDOW_W / 2.0, SHOULDER_RADIUS) else { return tabs };
    d.set_origin(0.0, 0.0);
    d.fill_figure(o.start, &o.segs, BLACK);
    if alpha <= 0.01 {
        return tabs;
    }
    d.alpha = alpha;
    let left = WINDOW_W / 2.0 - shape.w / 2.0;
    d.clip(Rect::new(left, 0.0, shape.w, shape.h), |d| match visual.mode {
        IslandMode::Compact => {
            if let Some(f) = visual.content.and_then(|k| reg.get(k)) {
                d.set_origin(left, 0.0);
                let half = shape.w / 2.0;
                guard("draw compact", || f.draw_compact(d, Rect::new(0.0, 0.0, half, shape.h), Rect::new(half, 0.0, half, shape.h)));
            }
        }
        IslandMode::Peek => {
            if let (Some(p), Some(f)) = (peek, visual.content.and_then(|k| reg.get(k))) {
                d.set_origin(left, 0.0);
                guard("draw peek", || f.draw_peek(d, Rect::new(0.0, 0.0, shape.w, shape.h), &p.payload));
            }
        }
        IslandMode::Expanded => {
            let mut x = left + PAGE_PADDING;
            for (kind, glyph, title) in reg.tabs() {
                let w = 11.0 + 13.0 + 6.0 + d.text_width(title, Font::Body) + 13.0;
                let r = Rect::new(x, TAB_Y, w, TAB_H);
                let on = visual.content == Some(kind);
                if on {
                    d.round(r, TAB_H / 2.0, BUTTON_FILL);
                }
                let c = if on { WHITE } else { SECONDARY };
                d.icon(glyph, 14.0, Rect::new(x + 10.0, TAB_Y, 15.0, TAB_H), c);
                d.text(title, Font::Body, Rect { x: x + 30.0, w: w - 30.0 - 13.0 + 2.0, ..r }, c);
                tabs.push((kind, r));
                x += w + 4.0;
            }
            if let Some(f) = visual.content.and_then(|k| reg.get(k)) {
                let page = Rect::new(0.0, 0.0, shape.w - 2.0 * PAGE_PADDING, (shape.h - PAGE_CHROME).max(0.0));
                d.set_origin(left + PAGE_PADDING, CONTENT_TOP);
                d.clip(Rect { x: -PAGE_PADDING, w: shape.w, ..page }, |d| {
                    guard("draw page", || f.draw_page(d, page));
                });
            }
        }
        _ => {}
    });
    d.set_origin(0.0, 0.0);
    tabs
}

pub struct Island {
    hwnd: HWND,
    gfx: Gfx,
    scale: f64,
    left_px: f64,
    monitor: RECT,
    w: Spring,
    h: Spring,
    r: Spring,
    alpha: Spring,
    hover: HoverDwell,
    input: PresenterInput,
    visual: IslandVisual,
    requested_page: Option<Kind>,
    period: u32,
    last_frame: Instant,
    click_through: bool,
    shown: bool,
    started: Instant,
    tabs: Vec<(Kind, Rect)>,
    captured: Option<(Kind, Area)>,
    over: Option<(Kind, Area, Point)>,
    wants_frames: bool,
    hide_in_fullscreen: bool,
    high_surrogate: Option<u16>,
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        // ponytail: right click quits until the tray menu (task 08) exists
        WM_RBUTTONUP => {
            with_app(|app| app.quit());
            return LRESULT(0);
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            return LRESULT(0);
        }
        _ => {}
    }
    match with_app(|app| app.dispatch(msg, w, l)) {
        Some(Some(r)) => r,
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

fn mods() -> (bool, bool, bool) {
    let down = |vk: u16| unsafe { GetKeyState(vk as i32) } < 0;
    (down(VK_CONTROL.0), down(VK_SHIFT.0), down(VK_MENU.0))
}

impl Island {
    pub fn create(_ctx: &FeatureCtx) -> Result<Self> {
        unsafe {
            _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let instance = GetModuleHandleW(None)?;
            let class = w!("DynamicIslandRust");
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: instance.into(), lpszClassName: class, ..Default::default() });
            let (monitor, scale) = monitors::primary();
            let (win_w, win_h) = ((WINDOW_W * scale).ceil() as i32, (WINDOW_H * scale).ceil() as i32);
            let left = monitor.left + (monitor.right - monitor.left - win_w) / 2;
            let hwnd = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                class,
                w!("Dynamic Island"),
                WS_POPUP,
                left,
                monitor.top,
                win_w,
                win_h,
                None,
                None,
                Some(instance.into()),
                None,
            )?;
            let gfx = Gfx::new(hwnd, win_w as u32, win_h as u32, scale)?;
            let (response, damping) = (0.42, 0.78);
            let idle = IDLE_PILL;
            let island = Self {
                hwnd,
                gfx,
                scale,
                left_px: left as f64,
                monitor,
                w: Spring::new(idle.w, response, damping),
                h: Spring::new(idle.h, response, damping),
                r: Spring::new(idle.r, response, damping),
                alpha: Spring::new(1.0, 0.25, 1.0),
                hover: HoverDwell::default(),
                input: PresenterInput::default(),
                visual: IslandVisual::default(),
                requested_page: None,
                period: 0,
                last_frame: Instant::now(),
                click_through: true,
                shown: false,
                started: Instant::now(),
                tabs: Vec::new(),
                captured: None,
                over: None,
                wants_frames: false,
                hide_in_fullscreen: true,
                high_surrogate: None,
            };
            SetTimer(Some(hwnd), CURSOR_TIMER, 50, None);
            SetTimer(Some(hwnd), SLOW_TIMER, 1000, None);
            log::info(format!("island window {}x{} px at scale {scale}", win_w, win_h));
            Ok(island)
        }
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn apply_settings(&mut self, s: &AppSettings) {
        self.input.idle_style = s.idle_style;
        self.hide_in_fullscreen = s.hide_in_fullscreen;
        self.input.hidden_by_fullscreen = s.hide_in_fullscreen && foreground::is_fullscreen(self.hwnd, self.monitor);
    }

    pub fn set_hidden_by_user(&mut self, hidden: bool) {
        self.input.hidden_by_user = hidden;
    }

    fn moving(&self) -> bool {
        let settled = |s: &Spring| (s.value - s.target).abs() < 0.01 && s.velocity.abs() < 0.01;
        !(settled(&self.w) && settled(&self.h) && settled(&self.r) && settled(&self.alpha))
    }

    /// One timer, as slow as what is on screen allows; none at rest.
    fn schedule(&mut self) {
        let period = if self.moving() {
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

    /// Catches up with the hub and the features after any event.
    pub fn sync(&mut self, reg: &mut Registry, ctx: &FeatureCtx) {
        let (page, _pulse, redraw) = {
            let mut hub = ctx.hub();
            (hub.take_requested_page(), hub.take_pulse(), hub.take_redraw())
        };
        // ponytail: the timer's pulse is drawn by task 02
        if let Some(kind) = page {
            self.requested_page = Some(kind);
            self.hover.enter();
            self.input.hovering = true;
        }
        if !self.recompute(reg, ctx) && redraw {
            self.draw(reg, ctx);
        }
    }

    /// True if the visual changed (and was drawn).
    fn recompute(&mut self, reg: &mut Registry, ctx: &FeatureCtx) -> bool {
        let (primary, secondary, peek) = {
            let hub = ctx.hub();
            (hub.primary(), hub.secondary(), hub.current_peek().map(|p| p.kind))
        };
        self.input.primary = primary;
        self.input.secondary = secondary;
        self.input.peek = peek;
        self.input.compact_content_w = primary.and_then(|k| reg.get(k)).map_or(140.0, |f| f.compact_width());
        let tabs: Vec<Kind> = reg.tabs().into_iter().map(|t| t.0).collect();
        let page = self.requested_page.or(primary).filter(|k| tabs.contains(k)).or(tabs.first().copied());
        self.input.requested_page = page;
        self.input.expanded_page_h = PAGE_CHROME + page.and_then(|k| reg.get(k)).map_or(0.0, |f| f.page_height());
        let v = compute(&self.input);
        ctx.set_visual(v);
        if v == self.visual {
            return false;
        }
        if (v.mode, v.content) != (self.visual.mode, self.visual.content) {
            self.alpha.value = 0.0;
            self.alpha.velocity = 0.0;
            self.alpha.target = 1.0;
        }
        self.visual = v;
        self.w.target = v.size.w;
        self.h.target = v.size.h;
        self.r.target = v.size.r;
        if !self.shown && v.mode != IslandMode::Hidden {
            self.shown = true;
            unsafe { _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE) };
        }
        self.draw(reg, ctx);
        self.schedule();
        true
    }

    fn draw(&mut self, reg: &mut Registry, ctx: &FeatureCtx) {
        let peek = ctx.hub().current_peek().cloned();
        let shape = IslandSize { w: self.w.value, h: self.h.value, r: self.r.value };
        let (visual, alpha) = (self.visual, self.alpha.value.clamp(0.0, 1.0) as f32);
        let mut tabs = Vec::new();
        let drawn = self.gfx.painter.frame(CLEAR, self.started.elapsed().as_secs_f64(), |d| tabs = paint(d, shape, &visual, alpha, peek.as_ref(), reg)).and_then(|_| self.gfx.present());
        self.tabs = tabs;
        if let Err(e) = drawn {
            // a lost device (driver update, GPU reset) must not leave the island dead
            log::warn(format!("render failed, recreating the device: {e}"));
            let (w, h) = ((WINDOW_W * self.scale).ceil() as u32, (WINDOW_H * self.scale).ceil() as u32);
            if let Ok(fresh) = Gfx::new(self.hwnd, w, h, self.scale) {
                self.gfx = fresh;
            }
        }
    }

    fn tick_features(&mut self, reg: &mut Registry, now: Instant) -> bool {
        let mut any = false;
        for f in reg.active() {
            any |= guard("tick", || f.tick(now)).unwrap_or(false);
        }
        any
    }

    fn on_frame(&mut self, reg: &mut Registry, ctx: &FeatureCtx) {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f64().min(1.0 / 30.0);
        self.last_frame = now;
        for s in [&mut self.w, &mut self.h, &mut self.r, &mut self.alpha] {
            s.step(dt);
        }
        self.wants_frames = self.tick_features(reg, now);
        self.draw(reg, ctx);
        if !self.moving() && self.visual.mode == IslandMode::Hidden && self.shown {
            self.shown = false;
            unsafe { _ = ShowWindow(self.hwnd, SW_HIDE) };
        }
        self.schedule();
    }

    fn cursor_dip(&self) -> Option<(f64, f64)> {
        let mut p = POINT::default();
        unsafe { GetCursorPos(&mut p) }.ok()?;
        Some(((p.x as f64 - self.left_px) / self.scale, (p.y - self.monitor.top) as f64 / self.scale))
    }

    fn on_cursor(&mut self, reg: &mut Registry, ctx: &FeatureCtx) {
        let now = Instant::now();
        if let Some((x, y)) = self.cursor_dip().filter(|_| self.shown) {
            let (half, h) = (self.w.value.max(0.0) / 2.0, self.h.value.max(0.0));
            let dx = (x - WINDOW_W / 2.0).abs();
            let inside = dx <= half && (0.0..=h).contains(&y);
            let near = dx <= half + HOVER_MARGIN && y <= h + HOVER_MARGIN;
            self.set_click_through(!inside);
            self.track_over(if inside { self.area_at(x, y) } else { None }, reg);
            if self.hover.update(inside, near, now) {
                if self.hover.hovering {
                    self.prefer_peek_page(reg);
                } else {
                    self.requested_page = None;
                }
                self.input.hovering = self.hover.hovering;
            }
        }
        ctx.hub().tick(now);
        if self.tick_features(reg, now) {
            self.wants_frames = true;
            self.draw(reg, ctx);
            self.schedule();
        }
    }

    /// Move / Leave for the feature under the cursor.
    fn track_over(&mut self, now: Option<(Kind, Area, Point)>, reg: &mut Registry) {
        if let Some((kind, area, pos)) = self.over {
            if now.map(|n| (n.0, n.1)) != Some((kind, area)) {
                if let Some(f) = reg.get(kind) {
                    guard("pointer", || f.on_pointer(&Pointer { kind: PointerKind::Leave, pos }, area));
                }
            }
        }
        if let Some((kind, area, pos)) = now {
            if self.over.map(|o| o.2) != Some(pos) {
                if let Some(f) = reg.get(kind) {
                    guard("pointer", || f.on_pointer(&Pointer { kind: PointerKind::Move, pos }, area));
                }
            }
        }
        self.over = now;
    }

    /// A window with no redirection bitmap catches clicks even where it is transparent, so it opts out while the cursor is off the shape.
    fn set_click_through(&mut self, on: bool) {
        if on == self.click_through || (on && self.captured.is_some()) {
            return;
        }
        self.click_through = on;
        unsafe {
            let ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let bit = WS_EX_TRANSPARENT.0 as isize;
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, if on { ex | bit } else { ex & !bit });
        }
    }

    /// Hovering or clicking a peek opens that activity's page.
    fn prefer_peek_page(&mut self, reg: &mut Registry) {
        if self.visual.mode == IslandMode::Peek {
            if let Some(kind) = self.visual.content.filter(|k| reg.get(*k).is_some_and(|f| f.has_page())) {
                self.requested_page = Some(kind);
            }
        }
    }

    fn shape_left(&self) -> f64 {
        WINDOW_W / 2.0 - self.w.value / 2.0
    }

    /// The feature area under a window point, with the point in that area's local coordinates.
    fn area_at(&self, x: f64, y: f64) -> Option<(Kind, Area, Point)> {
        let kind = self.visual.content?;
        let left = self.shape_left();
        match self.visual.mode {
            IslandMode::Compact => Some((kind, Area::Compact, Point { x: x - left, y })),
            IslandMode::Peek => Some((kind, Area::Peek, Point { x: x - left, y })),
            IslandMode::Expanded if y >= CONTENT_TOP => Some((kind, Area::Page, Point { x: x - left - PAGE_PADDING, y: y - CONTENT_TOP })),
            _ => None,
        }
    }

    fn local(&self, area: Area, x: f64, y: f64) -> Point {
        let left = self.shape_left();
        match area {
            Area::Page => Point { x: x - left - PAGE_PADDING, y: y - CONTENT_TOP },
            _ => Point { x: x - left, y },
        }
    }

    fn send(reg: &mut Registry, kind: Kind, area: Area, kind_of: PointerKind, pos: Point) -> bool {
        reg.get(kind).and_then(|f| guard("pointer", || f.on_pointer(&Pointer { kind: kind_of, pos }, area))).unwrap_or(false)
    }

    fn on_down(&mut self, x: f64, y: f64, reg: &mut Registry) {
        if let Some((kind, area, pos)) = self.area_at(x, y) {
            if Self::send(reg, kind, area, PointerKind::Down, pos) {
                self.captured = Some((kind, area));
                unsafe { SetCapture(self.hwnd) };
            }
        }
    }

    fn on_up(&mut self, x: f64, y: f64, reg: &mut Registry) {
        if let Some((kind, area)) = self.captured.take() {
            Self::send(reg, kind, area, PointerKind::Up, self.local(area, x, y));
            unsafe { _ = ReleaseCapture() };
            return;
        }
        if self.visual.mode == IslandMode::Expanded {
            if let Some((kind, _)) = self.tabs.iter().find(|(_, r)| r.contains(x, y)) {
                self.requested_page = Some(*kind);
                return;
            }
        }
        let handled = self.area_at(x, y).is_some_and(|(kind, area, pos)| Self::send(reg, kind, area, PointerKind::Up, pos));
        if !handled && self.visual.mode != IslandMode::Expanded {
            self.prefer_peek_page(reg);
            self.hover.enter();
            self.input.hovering = true;
        }
    }

    fn on_wheel(&mut self, delta: f64, reg: &mut Registry) {
        let Some((x, y)) = self.cursor_dip() else { return };
        if let Some((kind, area, pos)) = self.area_at(x, y) {
            Self::send(reg, kind, area, PointerKind::Wheel(delta), pos);
        }
    }

    fn on_key(&mut self, key: Key, reg: &mut Registry) -> bool {
        let Some(f) = self.visual.content.and_then(|k| reg.get(k)).filter(|f| f.wants_focus()) else { return false };
        guard("key", || f.on_key(&key)).unwrap_or(false)
    }

    /// The window messages the island handles; None = default processing.
    pub fn handle(&mut self, msg: u32, w: WPARAM, l: LPARAM, reg: &mut Registry, ctx: &FeatureCtx) -> Option<LRESULT> {
        let xy = || ((l.0 & 0xFFFF) as i16 as f64 / self.scale, (l.0 >> 16 & 0xFFFF) as i16 as f64 / self.scale);
        match msg {
            WM_TIMER => match w.0 {
                FRAME_TIMER => self.on_frame(reg, ctx),
                CURSOR_TIMER => self.on_cursor(reg, ctx),
                SLOW_TIMER => self.input.hidden_by_fullscreen = self.hide_in_fullscreen && foreground::is_fullscreen(self.hwnd, self.monitor),
                _ => return None,
            },
            WM_LBUTTONDOWN => {
                let (x, y) = xy();
                self.on_down(x, y, reg);
            }
            WM_LBUTTONUP => {
                let (x, y) = xy();
                self.on_up(x, y, reg);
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
                if let Some(c) = c {
                    self.on_key(Key::Char(c), reg);
                }
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }
}
