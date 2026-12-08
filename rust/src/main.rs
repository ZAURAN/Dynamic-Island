#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agent_io;
mod agents;
mod gfx;
mod island;
mod media;

use agent_io::{Inbound, Link, Options};
use agents::{Decision, Hub, PeekOp, PeekPayload};
use island::*;
use media::{Cmd, Snapshot};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{w, Result};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;

const FRAME_TIMER: usize = 1;
const CURSOR_TIMER: usize = 2;
const SLOW_TIMER: usize = 3;
const PAUSED_PRESENCE: Duration = Duration::from_secs(300);
const TRACK_PEEK: Duration = Duration::from_secs(3);
const VOLUME_PEEK: Duration = Duration::from_millis(1500);
const AGENT_PEEK: Duration = Duration::from_secs(4);
/// A button that just appeared cannot answer: a press that opened the island, or one under the cursor, never counts.
const ARM_DELAY: Duration = Duration::from_millis(400);
const PRIORITY_MEDIA: i32 = 60;
const PRIORITY_MEDIA_PAUSED: i32 = 20;
const PRIORITY_VOLUME: i32 = 80;

/// 4 bars, 3..16 DIP, driven by the real peak level, one step per 30 Hz tick.
struct Equalizer {
    h: [f64; 4],
    opacity: f64,
    started: Instant,
}

impl Equalizer {
    const OMEGA: [f64; 4] = [7.3, 9.1, 5.9, 8.4];
    const PHASE: [f64; 4] = [0.0, 1.7, 3.1, 4.6];
    const GAIN: [f64; 4] = [0.9, 1.2, 1.0, 0.8];
    const ATTACK: [f64; 4] = [0.6, 0.5, 0.55, 0.45];
    const RELEASE: [f64; 4] = [0.22, 0.3, 0.18, 0.26];
    const MIN: f64 = 3.0;
    const MAX: f64 = 16.0;

    fn new() -> Self {
        Self { h: [Self::MIN; 4], opacity: 0.4, started: Instant::now() }
    }

    /// True while bars still move.
    fn step(&mut self, playing: bool, peak: f64) -> bool {
        let t = self.started.elapsed().as_secs_f64();
        let level = if playing { peak.clamp(0.0, 1.0).sqrt().max(0.12) } else { 0.0 };
        let mut moving = false;
        for i in 0..4 {
            let target = if playing {
                Self::MIN + (Self::MAX - Self::MIN) * (level * Self::GAIN[i] * (0.55 + 0.45 * (t * Self::OMEGA[i] + Self::PHASE[i]).sin())).clamp(0.0, 1.0)
            } else {
                Self::MIN
            };
            let k = if target > self.h[i] { Self::ATTACK[i] } else { Self::RELEASE[i] };
            let h = self.h[i] + (target - self.h[i]) * k;
            moving |= (h - self.h[i]).abs() > 0.02;
            self.h[i] = h;
        }
        let to = if playing { 1.0 } else { 0.4 };
        self.opacity += (to - self.opacity) * 0.25;
        moving |= (to - self.opacity).abs() > 0.01;
        if !playing && !moving {
            self.h = [Self::MIN; 4];
            self.opacity = 0.4;
        }
        playing || moving
    }
}

struct App {
    hwnd: HWND,
    gfx: gfx::Gfx,
    fonts: gfx::FontsHandle,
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
    period: u32,
    last_frame: Instant,
    click_through: bool,
    shown: bool,
    tx: mpsc::Sender<Cmd>,
    shared: Arc<Mutex<Snapshot>>,
    media: Snapshot,
    audio: media::Audio,
    eq: Equalizer,
    eq_live: bool,
    peeks: PeekQueue,
    ever_played: bool,
    paused_at: Option<Instant>,
    serial: u64,
    volume: Option<(f32, bool)>,
    rebind_in: u32,
    hub: Hub,
    inbound: mpsc::Receiver<Inbound>,
    approvals_in_island: bool,
    agent_peeks: HashMap<String, PeekPayload>,
    started: Instant,
    scroll: f64,
    buttons_since: Instant,
    pending_ids: Vec<u64>,
    armed: Option<(u64, Decision)>,
}

thread_local! { static APP: RefCell<Option<App>> = const { RefCell::new(None) }; }

fn idle_input() -> PresenterInput {
    PresenterInput {
        primary: None,
        secondary: None,
        peek: None,
        hovering: false,
        pinned: false,
        force_expanded: false,
        requested_page: None,
        hidden_by_fullscreen: false,
        hidden_by_user: false,
        idle_style: IdleStyle::Pill,
        compact_content_w: 320.0,
        expanded_page_h: 156.0,
    }
}

impl App {
    fn moving(&self) -> bool {
        let settled = |s: &Spring| (s.value - s.target).abs() < 0.01 && s.velocity.abs() < 0.01;
        !(settled(&self.w) && settled(&self.h) && settled(&self.r) && settled(&self.alpha))
    }

    fn eq_visible(&self) -> bool {
        self.visual.content == Some(ActivityKind::Media) && matches!(self.visual.mode, IslandMode::Compact | IslandMode::Peek)
    }

    fn agent_motion_visible(&self) -> bool {
        if self.visual.content != Some(ActivityKind::Agents) {
            return false;
        }
        match self.visual.mode {
            IslandMode::Peek => matches!(self.current_agent_peek(), Some(PeekPayload::Permission(_))),
            IslandMode::Compact => self.hub.primary().is_some_and(|s| s.state.working()),
            IslandMode::Expanded => self.hub.any_working(),
            _ => false,
        }
    }

    fn current_agent_peek(&self) -> Option<&PeekPayload> {
        self.agent_peeks.get(&self.peeks.current.as_ref()?.key)
    }

    /// One timer, as slow as what is on screen allows; none at rest.
    fn schedule(&mut self) {
        let period = if self.moving() {
            15
        } else if self.agent_motion_visible() || (self.eq_visible() && (self.media.playing || self.eq_live)) {
            33
        } else if self.visual.mode == IslandMode::Expanded && self.media.playing {
            500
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

    fn recompute(&mut self) {
        self.input.peek = self.peeks.current.as_ref().map(|p| p.kind);
        let page = self.input.requested_page.or(self.input.primary).unwrap_or(ActivityKind::Media);
        self.input.expanded_page_h = gfx::PAGE_CHROME
            + if page == ActivityKind::Agents {
                gfx::agents_height(&self.hub)
            } else {
                gfx::PAGE_H + if self.media.sessions.len() > 1 { gfx::CHIPS_H } else { 0.0 }
            };
        let v = present(&self.input);
        if v == self.visual {
            return;
        }
        if (v.mode, v.content) != (self.visual.mode, self.visual.content) {
            self.buttons_since = Instant::now();
            self.armed = None;
            self.scroll = 0.0;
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
        self.draw();
        self.schedule();
    }

    fn on_frame(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f64().min(1.0 / 30.0);
        self.last_frame = now;
        for s in [&mut self.w, &mut self.h, &mut self.r, &mut self.alpha] {
            s.step(dt);
        }
        if self.eq_visible() {
            let peak = if self.media.playing { self.audio.peak() } else { 0.0 };
            self.eq_live = self.eq.step(self.media.playing, peak);
        }
        self.draw();
        if !self.moving() && self.visual.mode == IslandMode::Hidden && self.shown {
            self.shown = false;
            unsafe { _ = ShowWindow(self.hwnd, SW_HIDE) };
        }
        self.schedule();
    }

    fn draw(&mut self) {
        let scene = gfx::Scene {
            shape: IslandSize { w: self.w.value, h: self.h.value, r: self.r.value },
            mode: self.visual.mode,
            content: self.visual.content,
            alpha: self.alpha.value.clamp(0.0, 1.0) as f32,
            media: &self.media,
            bars: self.eq.h,
            bars_opacity: self.eq.opacity as f32,
            volume: self.volume.unwrap_or((0.0, false)),
            now: Instant::now(),
            hub: &self.hub,
            agent_peek: self.peeks.current.as_ref().and_then(|p| self.agent_peeks.get(&p.key)),
            clock: self.started.elapsed().as_secs_f64(),
            now_ms: agent_io::now_ms(),
            scroll: self.scroll,
        };
        if self.gfx.render(&scene).is_err() {
            // a lost device (driver update, GPU reset) must not leave the island dead
            if let Ok(fresh) = gfx::Gfx::new(self.hwnd, self.scale) {
                _ = fresh.render(&scene);
                self.gfx = fresh;
            }
        }
    }

    fn cursor_dip(&self, p: POINT) -> (f64, f64) {
        ((p.x as f64 - self.left_px) / self.scale, (p.y - self.monitor.top) as f64 / self.scale)
    }

    fn on_cursor(&mut self) {
        let now = Instant::now();
        let mut p = POINT::default();
        if self.shown && unsafe { GetCursorPos(&mut p) }.is_ok() {
            let (x, y) = self.cursor_dip(p);
            let (half, h) = (self.w.value.max(0.0) / 2.0, self.h.value.max(0.0));
            let dx = (x - WINDOW_W / 2.0).abs();
            let inside = dx <= half && (0.0..=h).contains(&y);
            let near = dx <= half + HOVER_MARGIN && y <= h + HOVER_MARGIN;
            self.set_click_through(!inside);
            if self.hover.update(inside, near, now) {
                if self.hover.hovering {
                    self.prefer_peek_page();
                } else {
                    self.input.requested_page = None;
                }
                self.input.hovering = self.hover.hovering;
                self.recompute();
            }
        }
        if self.peeks.tick(now) {
            self.recompute();
        }
        self.poll_volume(now);
    }

    fn poll_volume(&mut self, now: Instant) {
        // ponytail: polled rather than notified; costs one in-process COM call per tick, switch to IAudioEndpointVolumeCallback if it ever shows up
        let Some((level, muted)) = self.audio.volume() else { return };
        match self.volume {
            None => self.volume = Some((level, muted)),
            Some((l, m)) if m == muted && (l - level).abs() < 0.005 => {}
            Some(_) => {
                self.volume = Some((level, muted));
                self.peeks.enqueue(
                    PeekRequest { kind: ActivityKind::Volume, key: "volume".into(), duration: VOLUME_PEEK, sticky: false, priority: PRIORITY_VOLUME },
                    now,
                );
                if self.peeks.tick(now) {
                    self.recompute();
                }
                self.draw();
            }
        }
    }

    /// A window with no redirection bitmap catches clicks even where it is transparent, so it opts out while the cursor is off the shape.
    fn set_click_through(&mut self, on: bool) {
        if on == self.click_through {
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
    fn prefer_peek_page(&mut self) {
        if self.visual.mode == IslandMode::Peek && matches!(self.visual.content, Some(ActivityKind::Media | ActivityKind::Agents)) {
            self.input.requested_page = self.visual.content;
        }
    }

    fn update_presence(&mut self) {
        let now = Instant::now();
        let m = &self.media;
        let media = if m.track.is_some() && m.playing {
            self.ever_played = true;
            self.paused_at = None;
            PRIORITY_MEDIA
        } else if m.track.is_some() && self.ever_played {
            let since = *self.paused_at.get_or_insert(now);
            if now - since < PAUSED_PRESENCE { PRIORITY_MEDIA_PAUSED } else { 0 }
        } else {
            0
        };
        let agents = self.hub.presence();
        let of = |kind, priority: i32| (priority > 0).then_some(kind);
        let (first, second) = if agents > media { (of(ActivityKind::Agents, agents), of(ActivityKind::Media, media)) } else { (of(ActivityKind::Media, media), of(ActivityKind::Agents, agents)) };
        self.input.primary = first;
        self.input.secondary = second;
    }

    fn on_agents(&mut self) {
        while let Ok(m) = self.inbound.try_recv() {
            match m {
                Inbound::Hook(e) => self.hub.apply(e),
                Inbound::File(e) => self.hub.apply_from_file(e),
                Inbound::Ask { event, permission, answer } => {
                    if self.approvals_in_island && self.visual.mode != IslandMode::Hidden {
                        self.hub.request_permission(permission, answer);
                    } else {
                        self.hub.apply(event); // shown as «waiting in the terminal»
                        _ = answer.send(Decision::Terminal);
                    }
                }
                Inbound::Cancel(id) => self.hub.resolve(id, Decision::Terminal),
            }
        }
        self.sync_agents();
    }

    fn sync_agents(&mut self) {
        let now = Instant::now();
        for op in self.hub.drain_peeks() {
            match op {
                PeekOp::Show { key, payload, sticky, priority } => {
                    self.agent_peeks.insert(key.clone(), payload);
                    let duration = if sticky { Duration::ZERO } else { AGENT_PEEK };
                    self.peeks.enqueue(PeekRequest { kind: ActivityKind::Agents, key, duration, sticky, priority }, now);
                }
                PeekOp::Dismiss(key) => {
                    self.agent_peeks.remove(&key);
                    self.peeks.dismiss(&key, now);
                }
            }
        }
        let ids: Vec<u64> = self.hub.sessions().iter().filter_map(|s| s.pending.as_ref().map(|p| p.request_id)).collect();
        if ids != self.pending_ids {
            self.pending_ids = ids;
            self.buttons_since = now;
            self.armed = None;
        }
        self.scroll = self.scroll.min(self.max_scroll());
        self.update_presence();
        self.peeks.tick(now);
        self.recompute();
        self.draw();
        self.schedule();
    }

    fn max_scroll(&self) -> f64 {
        (gfx::agents_total(&self.hub) - gfx::agents_height(&self.hub)).max(0.0)
    }

    fn agents_page_open(&self) -> bool {
        self.visual.mode == IslandMode::Expanded && self.visual.content == Some(ActivityKind::Agents)
    }

    /// The permission button under the cursor: it answers exactly the request drawn in that row.
    fn pill_at(&self, x: f64, y: f64) -> Option<(u64, Decision)> {
        if !self.agents_page_open() {
            return None;
        }
        let rows = gfx::agent_rows(&self.fonts, &self.hub, self.w.value, self.scroll);
        let sessions = self.hub.sessions();
        rows.iter().zip(&sessions).find_map(|(row, s)| {
            let i = row.pills?.iter().position(|r| r.contains(x, y))?;
            Some((s.pending.as_ref()?.request_id, gfx::PILLS[i].1))
        })
    }

    fn on_press(&mut self, x: f64, y: f64) {
        self.armed = (self.buttons_since.elapsed() >= ARM_DELAY).then(|| self.pill_at(x, y)).flatten();
        if self.armed.is_some() {
            unsafe { SetCapture(self.hwnd) };
        }
    }

    fn on_wheel(&mut self, delta: f64) {
        if self.agents_page_open() {
            self.scroll = (self.scroll - delta / 120.0 * 40.0).clamp(0.0, self.max_scroll());
            self.draw();
        }
    }

    fn on_media(&mut self) {
        self.media = self.shared.lock().expect("media lock").clone();
        self.update_presence();
        if self.media.track_serial != self.serial {
            self.serial = self.media.track_serial;
            if self.media.track.is_some() {
                let now = Instant::now();
                self.peeks.enqueue(
                    PeekRequest { kind: ActivityKind::Media, key: "media".into(), duration: TRACK_PEEK, sticky: false, priority: PRIORITY_MEDIA },
                    now,
                );
                self.peeks.tick(now);
            }
        }
        self.recompute();
        self.draw();
        self.schedule();
    }

    fn on_slow(&mut self) {
        if self.hub.sweep(agent_io::now_ms()) {
            self.sync_agents();
        }
        if self.visual.content == Some(ActivityKind::Agents) {
            self.draw(); // the turn timers
        }
        self.update_presence();
        self.input.hidden_by_fullscreen = self.fullscreen_foreground();
        self.rebind_in = self.rebind_in.saturating_sub(1);
        if self.rebind_in == 0 {
            self.rebind_in = 5;
            self.audio.rebind();
        }
        self.recompute();
    }

    fn fullscreen_foreground(&self) -> bool {
        unsafe {
            let fg = GetForegroundWindow();
            if fg.is_invalid() || fg == self.hwnd {
                return false;
            }
            let mut class = [0u16; 32];
            let n = GetClassNameW(fg, &mut class).max(0) as usize;
            let name = String::from_utf16_lossy(&class[..n]);
            if matches!(name.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd") {
                return false;
            }
            let mut r = RECT::default();
            if GetWindowRect(fg, &mut r).is_err() {
                return false;
            }
            let m = self.monitor;
            let covers = r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom;
            // a maximized window with an auto-hidden taskbar also covers the monitor
            covers && !(IsZoomed(fg).as_bool() && (GetWindowLongPtrW(fg, GWL_STYLE) as u32 & WS_CAPTION.0) == WS_CAPTION.0)
        }
    }

    fn on_click(&mut self, x: f64, y: f64) {
        let armed = self.armed.take();
        if armed.is_some() {
            unsafe { _ = ReleaseCapture() };
            if armed == self.pill_at(x, y) {
                let (id, decision) = armed.expect("checked above");
                self.hub.resolve(id, decision);
                self.sync_agents();
            }
            return;
        }
        if self.visual.mode != IslandMode::Expanded {
            self.prefer_peek_page();
            self.hover.enter();
            self.input.hovering = true;
            self.recompute();
            return;
        }
        if let Some((kind, _)) = gfx::tab_rects(&self.fonts, self.w.value).into_iter().find(|(_, r)| r.contains(x, y)) {
            self.input.requested_page = Some(kind);
            self.recompute();
            return;
        }
        if self.agents_page_open() {
            let rows = gfx::agent_rows(&self.fonts, &self.hub, self.w.value, self.scroll);
            let sessions = self.hub.sessions();
            if let Some(dir) = rows.iter().zip(&sessions).find(|(row, _)| row.folder.contains(x, y)).and_then(|(_, s)| s.cwd.clone()) {
                if std::path::Path::new(&dir).is_dir() {
                    _ = std::process::Command::new("explorer.exe").arg(dir.trim_end_matches('\\')).spawn();
                }
            }
            return;
        }
        let m = &self.media;
        let chips = m.sessions.len() > 1;
        let l = gfx::page_layout(self.w.value);
        let cmd = if l.prev.contains(x, y) && m.can_prev {
            Some(Cmd::Previous)
        } else if l.play.contains(x, y) && m.can_play_pause {
            Some(Cmd::PlayPause)
        } else if l.next.contains(x, y) && m.can_next {
            Some(Cmd::Next)
        } else if (gfx::Rect { y: l.bar.y - 6.0, h: l.bar.h + 12.0, ..l.bar }).contains(x, y) && m.can_seek {
            m.duration.map(|d| Cmd::Seek(d.mul_f64(((x - l.bar.x) / l.bar.w).clamp(0.0, 1.0))))
        } else if chips {
            let rects = gfx::chip_rects(&self.fonts, m, l.left, l.chips_y);
            rects.iter().position(|r| r.contains(x, y)).map(|i| Cmd::Select(m.sessions[i].0.clone()))
        } else {
            None
        };
        if let Some(cmd) = cmd {
            _ = self.tx.send(cmd);
        }
    }
}

fn with_app(f: impl FnOnce(&mut App)) {
    APP.with(|a| {
        if let Some(app) = a.borrow_mut().as_mut() {
            f(app);
        }
    });
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            with_app(|app| match w.0 {
                FRAME_TIMER => app.on_frame(),
                CURSOR_TIMER => app.on_cursor(),
                SLOW_TIMER => app.on_slow(),
                _ => {}
            });
            LRESULT(0)
        }
        media::WM_MEDIA => {
            with_app(App::on_media);
            LRESULT(0)
        }
        agent_io::WM_AGENTS => {
            with_app(App::on_agents);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = ((l.0 & 0xFFFF) as i16 as f64, (l.0 >> 16 & 0xFFFF) as i16 as f64);
            with_app(|app| app.on_press(x / app.scale, y / app.scale));
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            with_app(|app| app.armed = None);
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = (w.0 >> 16 & 0xFFFF) as i16 as f64;
            with_app(|app| app.on_wheel(delta));
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = ((l.0 & 0xFFFF) as i16 as f64, (l.0 >> 16 & 0xFFFF) as i16 as f64);
            with_app(|app| app.on_click(x / app.scale, y / app.scale));
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        // ponytail: right click quits until the tray icon exists
        WM_RBUTTONUP | WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

fn run(options: Options) -> Result<()> {
    let config = agent_io::load_config(&options);
    for problem in agent_io::apply_command_line(&options, &config) {
        eprintln!("{problem}");
    }
    if options.connect_codex {
        eprintln!("{}", agent_io::CODEX_TRUST_HINT);
    }
    unsafe {
        _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(None)?;
        let class = w!("DynamicIslandRust");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: instance.into(), lpszClassName: class, ..Default::default() });

        let monitor = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        _ = GetMonitorInfoW(monitor, &mut info);
        let (mut dpi_x, mut dpi_y) = (96, 96);
        _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        let scale = dpi_x as f64 / 96.0;
        let (win_w, win_h) = ((WINDOW_W * scale).ceil() as i32, (WINDOW_H * scale).ceil() as i32);
        let left = info.rcMonitor.left + (info.rcMonitor.right - info.rcMonitor.left - win_w) / 2;

        let hwnd = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            class,
            w!("Dynamic Island"),
            WS_POPUP,
            left,
            info.rcMonitor.top,
            win_w,
            win_h,
            None,
            None,
            Some(instance.into()),
            None,
        )?;

        let idle = IDLE_PILL;
        let (response, damping) = (0.42, 0.78);
        let (tx, shared) = media::start(hwnd);
        let (agents_tx, inbound) = mpsc::channel();
        if config.agents_on {
            let link = Link::new(agents_tx, hwnd);
            if !agent_io::start_server(config.port, config.token.clone(), link.clone(), config.approval_timeout) {
                eprintln!("port {} is busy: agent hooks won't reach the island", config.port);
            }
            agent_io::Watcher::new(&options.codex_home_path(), agent_io::now_ms(), move |e| link.send_file(e)).spawn();
        }
        let mut app = App {
            hwnd,
            gfx: gfx::Gfx::new(hwnd, scale)?,
            fonts: gfx::FontsHandle::new()?,
            scale,
            left_px: left as f64,
            monitor: info.rcMonitor,
            w: Spring::new(idle.w, response, damping),
            h: Spring::new(idle.h, response, damping),
            r: Spring::new(idle.r, response, damping),
            alpha: Spring::new(1.0, 0.25, 1.0),
            hover: HoverDwell::default(),
            input: idle_input(),
            visual: IslandVisual { mode: IslandMode::Idle, content: None, size: idle, bubble: None },
            period: 0,
            last_frame: Instant::now(),
            click_through: true,
            shown: false,
            tx,
            shared,
            media: Snapshot::default(),
            audio: media::Audio::new(),
            eq: Equalizer::new(),
            eq_live: false,
            peeks: PeekQueue::default(),
            ever_played: false,
            paused_at: None,
            serial: 0,
            volume: None,
            rebind_in: 5,
            hub: Hub::default(),
            inbound,
            approvals_in_island: config.approvals_in_island,
            agent_peeks: HashMap::new(),
            started: Instant::now(),
            scroll: 0.0,
            buttons_since: Instant::now(),
            pending_ids: Vec::new(),
            armed: None,
        };
        app.input.hidden_by_fullscreen = app.fullscreen_foreground();
        if !app.input.hidden_by_fullscreen {
            app.shown = true;
            _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        app.draw();
        APP.with(|a| *a.borrow_mut() = Some(app));

        SetTimer(Some(hwnd), CURSOR_TIMER, 50, None);
        SetTimer(Some(hwnd), SLOW_TIMER, 1000, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

fn demo_media() -> Snapshot {
    let (w, h) = (64u32, 64u32);
    let bgra: Vec<u8> = (0..h).flat_map(|y| (0..w).flat_map(move |x| [(x * 3) as u8, 40, (200 - y * 2) as u8, 255])).collect();
    Snapshot {
        track: Some(media::Track { title: "Длинное название трека для проверки обрезки текста в острове".into(), artist: "Исполнитель".into(), album: "Альбом".into(), app: "Spotify".into() }),
        playing: true,
        position: Some(Duration::from_secs(83)),
        duration: Some(Duration::from_secs(214)),
        position_at: Some(Instant::now()),
        can_seek: true,
        can_next: true,
        can_prev: true,
        can_play_pause: true,
        artwork: Some(media::Artwork { id: 1, bgra: Arc::new(bgra), w, h }),
        accent: Some((230, 90, 60)),
        sessions: vec![("a".into(), "Spotify".into()), ("b".into(), "Chrome".into())],
        current: Some("a".into()),
        track_serial: 1,
    }
}

fn demo_agents() -> (Hub, Option<PeekPayload>) {
    use agents::{Event, Kind, Permission, Provider};
    let now = agent_io::now_ms();
    let e = |provider, id: &str, kind, ago: i64, cwd: Option<&str>, action: Option<&str>, message: Option<&str>| Event {
        provider,
        session: id.into(),
        kind,
        at: now - ago * 1000,
        cwd: cwd.map(Into::into),
        tool: None,
        action: action.map(Into::into),
        message: message.map(Into::into),
    };
    let mut hub = Hub::default();
    hub.apply(e(Provider::Claude, "island", Kind::PromptSubmitted, 134, Some("C:\\Projects\\dynamic-island"), None, None));
    hub.apply(e(Provider::Claude, "island", Kind::ToolStarted, 3, None, Some("Правит IslandWindow.cs"), None));
    hub.apply(e(Provider::Codex, "billing", Kind::PromptSubmitted, 71, Some("C:\\Projects\\billing"), None, None));
    hub.apply(e(Provider::Codex, "billing", Kind::ToolStarted, 2, None, Some("Запускает cargo test"), None));
    hub.apply(e(Provider::Claude, "landing", Kind::Stopped, 58, Some("C:\\Projects\\landing"), None, Some("Готово: все 34 теста прошли, сборка зелёная. Обновил README, поправил отступы в шапке лендинга и добавил тёмную тему.")));
    let p = Permission { request_id: 1, provider: Provider::Claude, session: "island".into(), tool: "Bash".into(), action: "Запускает npm test".into(), at: now, cwd: None };
    let (tx, rx) = mpsc::channel();
    std::mem::forget(rx);
    hub.request_permission(p.clone(), tx);
    (hub, Some(PeekPayload::Permission(p)))
}

fn shot(path: &str, name: &str) -> Result<()> {
    let media = demo_media();
    let (hub, permission) = demo_agents();
    let done = PeekPayload::Done { project: "landing".into(), subtitle: "Все тесты прошли".into() };
    let agent_peek = match name {
        "permission" => permission.as_ref(),
        "done" => Some(&done),
        _ => None,
    };
    let (mode, content, size) = match name {
        "agents-compact" => (IslandMode::Compact, Some(ActivityKind::Agents), compact(320.0)),
        "permission" | "done" => (IslandMode::Peek, Some(ActivityKind::Agents), PEEK),
        "agents" => (IslandMode::Expanded, Some(ActivityKind::Agents), expanded(gfx::PAGE_CHROME + gfx::agents_height(&hub))),
        "compact" => (IslandMode::Compact, Some(ActivityKind::Media), compact(320.0)),
        "peek" => (IslandMode::Peek, Some(ActivityKind::Media), PEEK),
        "volume" => (IslandMode::Peek, Some(ActivityKind::Volume), PEEK),
        "expanded" => (IslandMode::Expanded, Some(ActivityKind::Media), expanded(gfx::PAGE_CHROME + gfx::PAGE_H + gfx::CHIPS_H)),
        "sliver" => (IslandMode::Idle, None, IDLE_SLIVER),
        _ => (IslandMode::Idle, None, IDLE_PILL),
    };
    let scene = gfx::Scene { shape: size, mode, content, alpha: 1.0, media: &media, bars: [8.0, 14.0, 5.0, 11.0], bars_opacity: 1.0, volume: (0.62, false), now: Instant::now(), hub: &hub, agent_peek, clock: 0.7, now_ms: agent_io::now_ms(), scroll: 0.0 };
    gfx::shot(path, &scene, 1.5)
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [flag, path, scene] = args.as_slice() {
        if flag == "--shot" {
            return shot(path, scene);
        }
    }
    if args.first().is_some_and(|a| a == "--media-dump") {
        media_dump();
        return Ok(());
    }
    run(Options::parse(&args))
}

/// Headless check of the real SMTC and audio paths: opens no window, prints no track names.
fn media_dump() {
    let (_tx, shared) = media::start(HWND::default());
    std::thread::sleep(Duration::from_secs(4));
    let s = shared.lock().expect("media lock").clone();
    let audio = media::Audio::new();
    println!(
        "sessions={} current={} track={} title_chars={} artist={} playing={} duration={:?} seek={} next={} art={:?} accent={:?} peak={:.3} volume={:?}",
        s.sessions.len(),
        s.current.is_some(),
        s.track.is_some(),
        s.track.as_ref().map_or(0, |t| t.title.chars().count()),
        s.track.as_ref().is_some_and(|t| !t.artist.is_empty()),
        s.playing,
        s.duration,
        s.can_seek,
        s.can_next,
        s.artwork.as_ref().map(|a| (a.w, a.h)),
        s.accent,
        audio.peak(),
        audio.volume(),
    );
}
