//! Агенты: Claude Code and Codex sessions — the working one in compact, «Готово» / «Нужен ответ» peeks, the session list
//! with permission buttons on the page (C# `AgentsModule`, `AgentsFeature`, `AgentViews`).

use super::{priority, Area, Feature, FeatureCtx, IslandMode, Kind, PeekPayload, PeekRequest, Pointer, PointerKind};
use crate::agents::codex::Watcher;
use crate::agents::connections::{self, Agent, Connections};
use crate::agents::hub::{AgentPeek, Decision, Event, Hub, Kind as EventKind, PeekOp, Permission, Provider, Session, State};
use crate::agents::server::{self, now_ms, Inbound, Link};
use crate::app::log;
use crate::app::settings::{IdleStyle, IslandShape};
use crate::island::layout::{notch_radius, PEEK};
use crate::ui::render::{Draw, Font, Rect, Rgba};
use crate::ui::widgets::{self, BUTTON_FILL, GREEN, ORANGE, RED, SECONDARY, SEPARATOR, WHITE};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

const CLAUDE: Rgba = (0.851, 0.467, 0.341, 1.0);
const CODEX: Rgba = (0.961, 0.961, 0.969, 1.0);
// Brand marks on a 24×24 grid.
const PATH_CLAUDE: &str = "M 4.714 15.956 L 9.432 13.308 L 9.511 13.078 L 9.432 12.95 L 9.201 12.95 L 8.412 12.902 L 5.716 12.829 L 3.379 12.732 L 1.114 12.61 L 0.543 12.489 L 0.009 11.785 L 0.064 11.432 L 0.543 11.111 L 1.229 11.171 L 2.747 11.275 L 5.024 11.432 L 6.675 11.53 L 9.122 11.785 L 9.511 11.785 L 9.565 11.627 L 9.432 11.53 L 9.329 11.432 L 6.973 9.836 L 4.423 8.148 L 3.087 7.176 L 2.365 6.684 L 2.001 6.223 L 1.843 5.215 L 2.498 4.493 L 3.379 4.553 L 3.603 4.614 L 4.496 5.3 L 6.402 6.776 L 8.892 8.609 L 9.256 8.913 L 9.402 8.809 L 9.42 8.737 L 9.256 8.463 L 7.902 6.017 L 6.457 3.527 L 5.813 2.495 L 5.643 1.876 C 5.583 1.621 5.54 1.409 5.54 1.147 L 6.287 0.134 L 6.7 0 L 7.695 0.134 L 8.114 0.498 L 8.734 1.913 L 9.735 4.141 L 11.29 7.17 L 11.745 8.069 L 11.988 8.901 L 12.079 9.156 L 12.237 9.156 L 12.237 9.01 L 12.364 7.304 L 12.601 5.209 L 12.832 2.514 L 12.911 1.755 L 13.287 0.844 L 14.034 0.352 L 14.617 0.631 L 15.096 1.317 L 15.03 1.761 L 14.744 3.612 L 14.186 6.515 L 13.821 8.457 L 14.034 8.457 L 14.277 8.215 L 15.26 6.909 L 16.912 4.845 L 17.64 4.025 L 18.49 3.121 L 19.037 2.69 L 20.069 2.69 L 20.828 3.819 L 20.488 4.985 L 19.425 6.332 L 18.545 7.474 L 17.282 9.174 L 16.493 10.534 L 16.566 10.643 L 16.754 10.625 L 19.607 10.018 L 21.149 9.738 L 22.989 9.423 L 23.821 9.811 L 23.912 10.206 L 23.584 11.013 L 21.617 11.499 L 19.31 11.961 L 15.874 12.774 L 15.831 12.805 L 15.88 12.865 L 17.428 13.011 L 18.09 13.047 L 19.711 13.047 L 22.728 13.272 L 23.517 13.794 L 23.991 14.432 L 23.912 14.917 L 22.698 15.537 L 21.058 15.148 L 17.233 14.237 L 15.922 13.909 L 15.74 13.909 L 15.74 14.019 L 16.833 15.087 L 18.836 16.897 L 21.344 19.228 L 21.471 19.805 L 21.15 20.26 L 20.81 20.212 L 18.606 18.554 L 17.756 17.807 L 15.831 16.186 L 15.704 16.186 L 15.704 16.356 L 16.147 17.006 L 18.49 20.527 L 18.612 21.608 L 18.442 21.96 L 17.835 22.173 L 17.167 22.051 L 15.795 20.127 L 14.38 17.959 L 13.239 16.016 L 13.099 16.095 L 12.425 23.35 L 12.109 23.721 L 11.381 24 L 10.774 23.539 L 10.452 22.792 L 10.774 21.316 L 11.162 19.392 L 11.478 17.862 L 11.763 15.961 L 11.933 15.33 L 11.921 15.288 L 11.781 15.306 L 10.349 17.273 L 8.169 20.218 L 6.445 22.063 L 6.032 22.227 L 5.316 21.857 L 5.382 21.195 L 5.783 20.606 L 8.169 17.57 L 9.608 15.688 L 10.537 14.602 L 10.531 14.444 L 10.476 14.444 L 4.138 18.56 L 3.008 18.706 L 2.523 18.25 L 2.583 17.504 L 2.814 17.261 L 4.721 15.949 Z";
const PATH_CODEX: &str = "M 22.282 9.821 C 22.825 8.186 22.637 6.397 21.766 4.91 C 20.457 2.632 17.826 1.46 15.256 2.01 C 13.808 0.4 11.611 -0.317 9.492 0.131 C 7.373 0.579 5.653 2.123 4.981 4.182 C 3.293 4.528 1.836 5.585 0.983 7.082 C -0.34 9.357 -0.04 12.227 1.726 14.178 C 1.181 15.812 1.367 17.602 2.237 19.089 C 3.547 21.369 6.18 22.541 8.751 21.989 C 9.895 23.277 11.538 24.01 13.26 24 C 15.894 24.002 18.227 22.302 19.032 19.794 C 20.719 19.447 22.176 18.391 23.029 16.894 C 24.337 14.623 24.035 11.769 22.282 9.821 Z M 13.26 22.429 C 12.209 22.431 11.19 22.062 10.384 21.388 L 10.525 21.308 L 15.304 18.55 C 15.546 18.408 15.695 18.149 15.696 17.869 L 15.696 11.132 L 17.716 12.3 C 17.737 12.31 17.751 12.33 17.754 12.352 L 17.754 17.935 C 17.749 20.415 15.74 22.424 13.26 22.429 Z M 3.599 18.304 C 3.072 17.393 2.883 16.326 3.065 15.29 L 3.207 15.375 L 7.99 18.134 C 8.231 18.275 8.529 18.275 8.77 18.134 L 14.613 14.765 L 14.613 17.097 C 14.612 17.122 14.6 17.145 14.58 17.159 L 9.74 19.95 C 7.589 21.189 4.842 20.452 3.599 18.304 Z M 2.341 7.896 C 2.872 6.979 3.71 6.281 4.706 5.923 L 4.706 11.6 C 4.703 11.879 4.851 12.139 5.094 12.277 L 10.909 15.631 L 8.889 16.799 C 8.866 16.811 8.84 16.811 8.818 16.799 L 3.987 14.013 C 1.841 12.769 1.105 10.023 2.341 7.872 Z M 18.937 11.751 L 13.104 8.364 L 15.119 7.2 C 15.141 7.188 15.168 7.188 15.19 7.2 L 20.02 9.991 C 21.528 10.861 22.398 12.523 22.253 14.258 C 22.108 15.993 20.975 17.488 19.344 18.096 L 19.344 12.418 C 19.335 12.14 19.181 11.886 18.937 11.751 Z M 20.948 8.728 L 20.806 8.643 L 16.032 5.861 C 15.79 5.719 15.489 5.719 15.247 5.861 L 9.409 9.23 L 9.409 6.897 C 9.406 6.873 9.417 6.85 9.437 6.836 L 14.268 4.049 C 15.779 3.179 17.657 3.26 19.088 4.258 C 20.518 5.256 21.243 6.99 20.948 8.709 Z M 8.306 12.863 L 6.287 11.699 C 6.266 11.687 6.252 11.666 6.248 11.643 L 6.248 6.074 C 6.251 4.33 7.26 2.745 8.84 2.005 C 10.419 1.266 12.283 1.506 13.624 2.621 L 13.482 2.701 L 8.704 5.459 C 8.462 5.601 8.313 5.86 8.311 6.14 Z M 9.404 10.498 L 12.006 8.998 L 14.613 10.498 L 14.613 13.497 L 12.016 14.997 L 9.409 13.497 Z";

const AGENTS_MIN_H: f64 = 128.0;
const AGENTS_MAX_H: f64 = 328.0;
const ROW_BASE: f64 = 56.0;
const ROW_EXTRA: f64 = 36.0;
const AGENT_PEEK: Duration = Duration::from_secs(4);
/// A button that just appeared cannot answer: a press that opened the island, or one under the cursor, never counts.
const ARM_DELAY: Duration = Duration::from_millis(400);
const SWEEP_EVERY: Duration = Duration::from_secs(1);
pub const PILLS: [(&str, Decision); 3] = [("Разрешить", Decision::Allow), ("Отклонить", Decision::Deny), ("В терминале", Decision::Terminal)];

/// Star turn (6 s), breath (0.9 to 1.0, 1.2 s period) at `t` seconds.
fn glyph_motion(t: f64) -> (f64, f64) {
    (t * 60.0 % 360.0, 0.9 + 0.05 * (1.0 - (std::f64::consts::PI * t / 0.6).cos()))
}

fn time(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn elapsed(now_ms: i64, started: i64) -> String {
    time(Duration::from_millis((now_ms - started).max(0) as u64))
}

/// The longest project name in compact; the space between it and the right side.
const COMPACT_NAME_MAX: f64 = 170.0;
const COMPACT_GAP: f64 = 16.0;

/// What compact says on the right: the time of the turn or what the session waits for.
fn compact_label(p: &Session, now_ms: i64) -> (String, Rgba) {
    match p.state {
        State::Thinking | State::RunningTool => (elapsed(now_ms, p.turn_started), SECONDARY),
        State::WaitingPermission => (if p.pending.is_some() { "Разрешение" } else { "В терминале" }.to_string(), ORANGE),
        State::WaitingInput => ("Ждёт тебя".to_string(), SECONDARY),
        State::Error => ("Ошибка".to_string(), RED),
        _ => (String::new(), SECONDARY),
    }
}

/// The round badge with the number of sessions, by the width of its text.
fn badge_width(text_w: f64) -> f64 {
    (text_w + 10.0).max(18.0)
}

fn one_line(s: &str) -> String {
    s.split(['\n', '\r', '\t']).map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ")
}

fn status(s: &Session) -> (String, Rgba) {
    match s.state {
        State::Thinking => (s.action.clone().unwrap_or_else(|| "Думает…".into()), SECONDARY),
        State::RunningTool => (s.action.clone().unwrap_or_else(|| "Работает".into()), SECONDARY),
        State::WaitingPermission => match &s.pending {
            Some(p) => (format!("Просит: {}", p.action), ORANGE),
            None => ("Ждёт ответа в терминале".into(), ORANGE),
        },
        State::WaitingInput => (if s.action.as_deref() == Some("Прервано") { "Прервано · ждёт тебя" } else { "Ждёт тебя" }.into(), SECONDARY),
        State::Done => ("Готово".into(), GREEN),
        State::Error => ("Ошибка".into(), RED),
        State::Starting => ("Запущен".into(), SECONDARY),
    }
}

fn row_height(s: &Session) -> f64 {
    ROW_BASE + if s.has_message() { ROW_EXTRA } else { 0.0 } + if s.pending.is_some() { ROW_EXTRA } else { 0.0 }
}

pub fn agents_total(hub: &Hub) -> f64 {
    hub.sessions().iter().map(|s| row_height(s)).sum()
}

/// Height of the session list; what does not fit scrolls.
pub fn agents_height(hub: &Hub) -> f64 {
    agents_total(hub).clamp(AGENTS_MIN_H, AGENTS_MAX_H)
}

fn pill_rects(d: &Draw, x: f64, y: f64) -> [Rect; 3] {
    let mut x = x;
    PILLS.map(|(label, _)| {
        let r = Rect { x, y, w: d.text_width(label, Font::Compact) + 28.0, h: 28.0 };
        x += r.w + 8.0;
        r
    })
}

/// Semibold labels, «Разрешить» orange with black text (C# chips).
fn pills(d: &Draw, rects: &[Rect; 3]) {
    for (i, r) in rects.iter().enumerate() {
        let (fill, fg) = if i == 0 { (ORANGE, widgets::BLACK) } else { (BUTTON_FILL, WHITE) };
        d.round(*r, r.h / 2.0, fill);
        d.text(PILLS[i].0, Font::Compact, Rect { x: r.x + 14.0, w: r.w - 28.0, ..*r }, fg);
    }
}

/// Claude starburst (coral) or Codex mark (white); working, the star turns and breathes (not with reduced motion).
fn glyph(d: &Draw, provider: Provider, working: bool, x: f64, cy: f64, size: f64) {
    let (angle, scale) = if working && !crate::ui::stage::reduced_motion() { glyph_motion(d.clock) } else { (0.0, 1.0) };
    let (mark, c) = if provider == Provider::Codex { (PATH_CODEX, CODEX) } else { (PATH_CLAUDE, CLAUDE) };
    d.path(mark, (x + size / 2.0, cy), size * scale, angle, c);
}

/// The session's state on its mark, by shape as well as color: a dot when it waits for permission, a check when done,
/// a cross on error; nothing while it works or idles. Sits on the mark's lower right, cut out of it by a black ring.
fn state_badge(d: &Draw, state: State, x: f64, cy: f64, size: f64) {
    let c = match state {
        State::WaitingPermission => ORANGE,
        State::Done => GREEN,
        State::Error => RED,
        _ => return,
    };
    let b = (size * 0.5).max(8.0);
    let (bx, by) = (x + size - b * 0.55, cy + size / 2.0 - b * 0.55);
    d.round(Rect { x: bx - 2.0, y: by - 2.0, w: b + 4.0, h: b + 4.0 }, b / 2.0 + 2.0, widgets::BLACK);
    d.round(Rect { x: bx, y: by, w: b, h: b }, b / 2.0, c);
    let p = |a: f64, q: f64| (bx + a * b, by + q * b);
    let w = (b * 0.16).max(1.2);
    match state {
        State::Done => {
            d.line(p(0.27, 0.52), p(0.43, 0.68), w, widgets::BLACK);
            d.line(p(0.43, 0.68), p(0.73, 0.35), w, widgets::BLACK);
        }
        State::Error => {
            d.line(p(0.32, 0.32), p(0.68, 0.68), w, widgets::BLACK);
            d.line(p(0.68, 0.32), p(0.32, 0.68), w, widgets::BLACK);
        }
        _ => {}
    }
}

/// What one drawn session row answers to.
struct RowHit {
    folder: Rect,
    cwd: Option<String>,
    pills: Option<([Rect; 3], u64)>,
}

/// A permission button answers only a full click: pressed and released on it, the press at least 0.4 s after the buttons
/// appeared — a press that opened the island, or a button that appeared under the cursor, never counts (C# `FullClick`).
#[derive(Default)]
pub struct FullClick {
    shown_at: Option<Instant>,
    armed: bool,
}

impl FullClick {
    pub fn shown(&mut self, now: Instant) {
        (self.shown_at, self.armed) = (Some(now), false);
    }

    pub fn hidden(&mut self) {
        (self.shown_at, self.armed) = (None, false);
    }

    pub fn press(&mut self, now: Instant) -> bool {
        self.armed = self.shown_at.is_some_and(|t| now.saturating_duration_since(t) >= ARM_DELAY);
        self.armed
    }

    pub fn release(&mut self, inside: bool) -> bool {
        std::mem::take(&mut self.armed) && inside
    }

    pub fn cancel(&mut self) {
        self.armed = false;
    }
}

pub struct AgentsFeature {
    ctx: FeatureCtx,
    hub: Hub,
    running: bool,
    watcher: Option<Arc<AtomicBool>>,
    scroll: f64,
    click: FullClick,
    pending_ids: Vec<u64>,
    pressed: Option<(u64, Decision)>,
    rows: Vec<RowHit>,
    seen_visual: (IslandMode, Option<Kind>),
    swept_at: Instant,
    shown_second: i64,
}

/// Starts the hook server for the whole app (hooks, and `show-settings` from a second launch). A busy port: logged, the
/// island runs without hooks, `Connections::server()` tells the settings window.
pub fn start_server(ctx: &FeatureCtx) {
    let s = ctx.settings();
    let port = connections::port(ctx);
    let poster = ctx.poster();
    let link = Link::new(move |m| match m {
        Inbound::ShowSettings => poster.post(Box::new(|app| app.open_settings())),
        m => poster.post_feature::<AgentsFeature>(move |f, ctx| f.inbound(m, ctx)),
    });
    let listening = server::start(port, s.hook_token.clone(), link, approval_timeout(ctx));
    if listening {
        log::info(format!("hook server on 127.0.0.1:{port}"));
    } else {
        log::warn(format!("port {port} is busy: agent hooks won't reach the island"));
    }
    Connections::get(ctx).set_server(port, listening);
}

struct ApprovalTimeout(server::Timeout);

/// The hook server's approval window (seconds), set from the current settings, clamped to 15..300.
fn approval_timeout(ctx: &FeatureCtx) -> server::Timeout {
    let t = ctx.service(|| ApprovalTimeout(Arc::default())).0.clone();
    t.store(ctx.settings().approval_timeout_sec.clamp(15, 300) as u64, Ordering::Relaxed);
    t
}

impl AgentsFeature {
    pub fn new(ctx: &FeatureCtx) -> Self {
        Self {
            ctx: ctx.clone(),
            hub: Hub::default(),
            running: false,
            watcher: None,
            scroll: 0.0,
            click: FullClick::default(),
            pending_ids: Vec::new(),
            pressed: None,
            rows: Vec::new(),
            seen_visual: (IslandMode::Idle, None),
            swept_at: Instant::now(),
            shown_second: 0,
        }
    }

    /// News from the hook server and the Codex watcher.
    pub fn inbound(&mut self, m: Inbound, ctx: &FeatureCtx) {
        if !self.running {
            if let Inbound::Ask { answer, .. } = m {
                _ = answer.send(Decision::Terminal); // «Агенты» off: the agent asks in its terminal
            }
            return;
        }
        let s = ctx.settings();
        // hidden by the user or a fullscreen app: nobody can click (the Hidden idle style still shows activity)
        let shown = ctx.visual().mode != IslandMode::Hidden || s.idle_style == IdleStyle::Hidden;
        self.hub.receive(m, s.approvals_in_island && shown);
        self.sync();
    }

    /// Hub changes → peeks, presence, a frame.
    fn sync(&mut self) {
        for op in self.hub.drain_peeks() {
            match op {
                PeekOp::Show { key, payload, sticky, priority } => {
                    let duration = if sticky { Duration::ZERO } else { AGENT_PEEK };
                    self.ctx.hub().request_peek(PeekRequest { kind: Kind::Agents, key, duration, sticky, priority, payload: PeekPayload::new(payload) });
                }
                PeekOp::Dismiss(key) => self.ctx.hub().dismiss_peek(&key),
            }
        }
        let ids: Vec<u64> = self.hub.sessions().iter().filter_map(|s| s.pending.as_ref().map(|p| p.request_id)).collect();
        if ids != self.pending_ids {
            if ids.is_empty() {
                self.click.hidden();
            } else {
                self.click.shown(Instant::now()); // new buttons count their own 0.4 s
            }
            self.pending_ids = ids;
            self.pressed = None;
        }
        self.scroll = self.scroll.min(self.max_scroll());
        let presence = self.hub.presence();
        let mut hub = self.ctx.hub();
        if hub.presence(Kind::Agents) != presence {
            hub.set_presence(Kind::Agents, presence);
        }
        hub.redraw();
    }

    fn max_scroll(&self) -> f64 {
        (agents_total(&self.hub) - agents_height(&self.hub)).max(0.0)
    }

    /// A new screen (mode or content changed): buttons wait again, the list scrolls to the top.
    fn note_visual(&mut self) {
        let v = self.ctx.visual();
        if (v.mode, v.content) != self.seen_visual {
            self.seen_visual = (v.mode, v.content);
            if !self.pending_ids.is_empty() {
                self.click.shown(Instant::now());
            }
            self.pressed = None;
            self.scroll = 0.0;
        }
    }

    /// The permission button under the cursor: it answers exactly the request drawn in that row.
    fn pill_at(&self, x: f64, y: f64) -> Option<(u64, Decision)> {
        self.rows.iter().find_map(|row| {
            let (rects, id) = row.pills.as_ref()?;
            let i = rects.iter().position(|r| r.contains(x, y))?;
            Some((*id, PILLS[i].1))
        })
    }

    fn rim(&self, d: &mut Draw, r: Rect, radius: f64, inset: f64, width: f64, alpha: f32) {
        let a = d.alpha;
        d.alpha = a * alpha;
        // an orange rim all around, inside the shape (C# permission peek)
        d.stroke_round(Rect { x: r.x + inset, y: r.y + inset, w: r.w - 2.0 * inset, h: r.h - 2.0 * inset }, (radius - inset).max(1.0), width, ORANGE);
        d.alpha = a;
    }

    /// The C# `ApplyDemo` sessions of a scene.
    fn demo_hub(scenario: &str) -> Hub {
        let now = now_ms();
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
        const ANSWER: &str = "Готово: все 34 теста прошли, сборка зелёная. Обновил README, поправил отступы в шапке лендинга и добавил тёмную тему.";
        let c = Provider::Claude;
        let mut hub = Hub::default();
        hub.apply(e(c, "demo-island", EventKind::PromptSubmitted, 134, Some("C:\\Projects\\dynamic-island"), None, None));
        hub.apply(e(c, "demo-island", EventKind::ToolStarted, 3, None, Some("Правит IslandWindow.cs"), None));
        match scenario {
            "agents" | "agents-compact" | "bubble" => {
                hub.apply(e(c, "demo-landing", EventKind::PromptSubmitted, 300, Some("C:\\Projects\\landing"), None, None));
                hub.apply(e(c, "demo-landing", EventKind::Stopped, 58, None, None, Some(ANSWER)));
                hub.apply(e(c, "demo-api", EventKind::PromptSubmitted, 400, Some("C:\\Projects\\api"), None, None));
                hub.apply(e(c, "demo-api", EventKind::WaitingInput, 100, None, None, None));
            }
            "permission" => {
                let p = Permission { request_id: 1, provider: c, session: "demo-island".into(), tool: "Bash".into(), action: "Запускает npm test".into(), at: now, cwd: None };
                let (tx, rx) = mpsc::channel();
                std::mem::forget(rx);
                hub.request_permission(p, tx);
            }
            "done" => {
                hub.apply(e(c, "demo-landing", EventKind::PromptSubmitted, 90, Some("C:\\Projects\\landing"), None, None));
                hub.drain_peeks();
                hub.apply(e(c, "demo-landing", EventKind::Stopped, 0, None, None, Some(ANSWER)));
            }
            _ => {}
        }
        hub
    }
}

impl Feature for AgentsFeature {
    fn kind(&self) -> Kind {
        Kind::Agents
    }

    fn title(&self) -> &'static str {
        "Агенты"
    }

    fn glyph(&self) -> &'static str {
        "\u{E99A}"
    }

    fn has_page(&self) -> bool {
        true
    }

    /// Hugs the name and what is on the right: a short name leaves no hole in the middle.
    fn compact_width(&self) -> f64 {
        let Some(p) = self.hub.primary() else { return 140.0 };
        let m = self.ctx.measure();
        // every digit as wide as «0»: the shape does not twitch each second
        let steady: String = compact_label(p, now_ms()).0.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect();
        let label = if steady.is_empty() { 0.0 } else { m.text_width(&steady, Font::Body) + 2.0 };
        let n = self.hub.sessions().len();
        let badge = if n > 1 { badge_width(m.text_width(&n.to_string(), Font::Caption) + 1.0) + 8.0 } else { 0.0 };
        let right = label + badge;
        let name = (m.text_width(&p.project(), Font::Body) + 2.0).min(COMPACT_NAME_MAX);
        38.0 + name + if right > 0.0 { COMPACT_GAP + right } else { 0.0 } + 14.0
    }

    fn page_height(&self) -> f64 {
        agents_height(&self.hub)
    }

    fn draw_compact(&mut self, d: &mut Draw, left: Rect, right: Rect) {
        self.note_visual();
        let Some(p) = self.hub.primary() else { return };
        let cy = left.cy();
        glyph(d, p.provider, p.state.working(), left.x + 14.0, cy, 16.0);
        state_badge(d, p.state, left.x + 14.0, cy, 16.0);
        let mut x = right.right() - 14.0;
        let (label, c) = compact_label(p, d.now_ms);
        if !label.is_empty() {
            let w = d.text_width(&label, Font::Body) + 2.0;
            x -= w;
            d.text(&label, Font::Body, Rect { x, y: cy - 10.0, w, h: 20.0 }, c);
        }
        let n = self.hub.sessions().len();
        if n > 1 {
            let text = n.to_string();
            let text_w = d.text_width(&text, Font::Caption) + 1.0;
            let w = badge_width(text_w);
            x -= w + 8.0;
            let r = Rect { x, y: cy - 9.0, w, h: 18.0 };
            d.round(r, 9.0, BUTTON_FILL);
            d.text(&text, Font::Caption, Rect { x: x + (w - text_w) / 2.0, w: text_w, ..r }, WHITE);
        }
        let name_x = left.x + 38.0;
        d.text(&p.project(), Font::Body, Rect { x: name_x, y: cy - 10.0, w: (x - 8.0 - name_x).clamp(0.0, COMPACT_NAME_MAX), h: 20.0 }, WHITE);
    }

    fn draw_peek(&mut self, d: &mut Draw, r: Rect, payload: &PeekPayload) {
        self.note_visual();
        let (left, right, cy) = (r.x, r.right(), r.cy());
        match payload.get::<AgentPeek>() {
            Some(AgentPeek::Permission(p)) => {
                let pulse = (0.675 + 0.325 * (std::f64::consts::PI * d.clock).cos()) as f32;
                let (rim, radius) = match self.ctx.settings().island_shape {
                    IslandShape::Island => (r, PEEK.r),
                    // the rounded top goes past the screen edge with the shape's own (`Capsule::hung`)
                    IslandShape::Notch => {
                        let radius = notch_radius(PEEK);
                        (Rect { y: r.y - radius, h: r.h + radius, ..r }, radius)
                    }
                };
                self.rim(d, rim, radius, 3.5, 7.0, pulse * 0.22);
                self.rim(d, rim, radius, 1.0, 2.0, pulse);
                glyph(d, p.provider, false, left + 18.0, 20.0, 16.0);
                let project = self.hub.sessions().iter().find(|x| x.provider == p.provider && x.id == p.session).map_or(p.provider.name().to_string(), |x| x.project());
                let project_w = d.text_width(&project, Font::PeekSub).min(130.0) + 2.0;
                let title = if p.action.is_empty() { "Нужно разрешение" } else { &p.action };
                d.text(title, Font::PeekTitle, Rect { x: left + 42.0, y: 9.0, w: right - 18.0 - project_w - 8.0 - left - 42.0, h: 22.0 }, WHITE);
                d.text(&project, Font::PeekSub, Rect { x: right - 18.0 - project_w, y: 9.0, w: project_w, h: 22.0 }, SECONDARY);
                pills(d, &pill_rects(d, left + 18.0, r.bottom() - 14.0 - 28.0));
            }
            Some(AgentPeek::Done { project, subtitle }) => {
                widgets::circle(d, left + 18.0, cy, 44.0);
                widgets::check(d, left + 28.0, cy - 12.0, 24.0);
                widgets::peek_texts(d, left + 74.0, right, cy, &format!("Готово · {project}"), subtitle, SECONDARY);
            }
            Some(AgentPeek::Notice { provider, title, subtitle, warning }) => {
                widgets::circle(d, left + 18.0, cy, 44.0);
                glyph(d, *provider, false, left + 30.0, cy, 20.0);
                if *warning {
                    state_badge(d, State::WaitingPermission, left + 30.0, cy, 20.0);
                }
                widgets::peek_texts(d, left + 74.0, right, cy, title, subtitle, if *warning { ORANGE } else { SECONDARY });
            }
            None => {}
        }
    }

    fn draw_page(&mut self, d: &mut Draw, r: Rect) {
        self.note_visual();
        self.rows.clear();
        let (x, right) = (r.x, r.right());
        let sessions = self.hub.sessions();
        if sessions.is_empty() {
            let cy = r.cy();
            glyph(d, Provider::Claude, false, r.x + r.w / 2.0 - 14.0, cy - 30.0, 28.0);
            let centered = |t: &str, f: Font, y: f64, c: Rgba| {
                let w = d.text_width(t, f) + 2.0;
                d.text(t, f, Rect { x: r.x + r.w / 2.0 - w / 2.0, y, w, h: 20.0 }, c);
            };
            centered("Сессий нет", Font::Project, cy - 8.0, WHITE);
            centered("Запустите Claude Code или Codex", Font::Caption, cy + 14.0, SECONDARY);
            return;
        }
        let scroll = self.scroll;
        let mut rows = Vec::new();
        d.clip(r, |d| {
            let mut y = r.y - scroll;
            for (i, p) in sessions.iter().enumerate() {
                let h = row_height(p);
                if i > 0 {
                    d.round(Rect { x, y, w: right - x, h: 1.0 }, 0.0, SEPARATOR);
                }
                let cy = y + 8.0 + 20.0;
                glyph(d, p.provider, p.state.working(), x, cy, 18.0);
                state_badge(d, p.state, x, cy, 18.0);
                let mut text_right = right - 36.0;
                d.round(Rect { x: right - 28.0, y: y + 14.0, w: 28.0, h: 28.0 }, 14.0, (1.0, 1.0, 1.0, 0.08)); // the folder button's disc
                d.icon("\u{E8B7}", 14.0, Rect { x: right - 28.0, y: y + 14.0, w: 28.0, h: 28.0 }, if p.cwd.is_some() { SECONDARY } else { (SECONDARY.0, SECONDARY.1, SECONDARY.2, SECONDARY.3 * 0.35) }); // outline folder
                if p.state.working() {
                    let t = elapsed(d.now_ms, p.turn_started);
                    let w = d.text_width(&t, Font::Small) + 2.0;
                    d.text(&t, Font::Small, Rect { x: text_right - w, y: cy - 9.0, w, h: 18.0 }, SECONDARY);
                    text_right -= w + 6.0;
                }
                let tx = x + 30.0;
                let tw = (text_right - 8.0 - tx).max(0.0);
                d.text(&p.project(), Font::Project, Rect { x: tx, y: y + 10.0, w: tw, h: 20.0 }, WHITE);
                let (text, c) = status(p);
                d.text(&text, Font::Small, Rect { x: tx, y: y + 30.0, w: tw, h: 16.0 }, c);
                if p.has_message() {
                    d.text(&one_line(p.last_message.as_deref().unwrap_or("")), Font::Wrapped, Rect { x: tx, y: y + 50.0, w: right - tx, h: 32.0 }, SECONDARY);
                }
                let pill_hit = p.pending.as_ref().map(|pending| {
                    let rects = pill_rects(d, tx, y + h - 8.0 - 28.0);
                    pills(d, &rects);
                    (rects, pending.request_id)
                });
                rows.push(RowHit { folder: Rect { x: right - 28.0, y: y + 14.0, w: 28.0, h: 28.0 }, cwd: p.cwd.clone(), pills: pill_hit });
                y += h;
            }
        });
        self.rows = rows;
    }

    fn on_pointer(&mut self, ev: &Pointer, area: Area) -> bool {
        if area != Area::Page {
            return false;
        }
        let (x, y) = (ev.pos.x, ev.pos.y);
        match ev.kind {
            PointerKind::Down => {
                let hit = self.pill_at(x, y);
                self.pressed = hit.filter(|_| self.click.press(Instant::now()));
                self.pressed.is_some()
            }
            PointerKind::Up => {
                if let Some(pressed) = self.pressed.take() {
                    if self.click.release(self.pill_at(x, y) == Some(pressed)) {
                        self.hub.resolve(pressed.0, pressed.1);
                        self.sync();
                    }
                    return true;
                }
                if let Some(dir) = self.rows.iter().find(|row| row.folder.contains(x, y)).and_then(|row| row.cwd.clone()) {
                    if std::path::Path::new(&dir).is_dir() {
                        _ = std::process::Command::new("explorer.exe").arg(dir.trim_end_matches('\\')).spawn();
                    }
                }
                true
            }
            PointerKind::Wheel(delta) => {
                self.scroll = (self.scroll - delta / 120.0 * 40.0).clamp(0.0, self.max_scroll());
                self.ctx.hub().redraw();
                true
            }
            PointerKind::Leave => {
                self.pressed = None;
                self.click.cancel();
                false
            }
            PointerKind::Move => false,
        }
    }

    fn tick(&mut self, now: Instant) -> bool {
        // ponytail: polls the settings every tick (a snapshot copy); a settings-changed hook for features if it ever shows up
        approval_timeout(&self.ctx);
        if self.running && now - self.swept_at >= SWEEP_EVERY {
            self.swept_at = now;
            if self.hub.sweep(now_ms()) {
                self.sync();
            }
            Connections::get(&self.ctx).sync_port(&self.ctx); // a new hook port: connected agents get it
        }
        let motion = match self.ctx.visible_area(Kind::Agents) {
            Some(Area::Peek) => self.ctx.hub().current_peek().is_some_and(|p| matches!(p.payload.get::<AgentPeek>(), Some(AgentPeek::Permission(_)))),
            Some(Area::Compact) => self.hub.primary().is_some_and(|s| s.state.working()),
            Some(Area::Page) => self.hub.any_working(),
            None => false,
        };
        if motion && !self.ctx.is_demo() {
            return true;
        }
        // the turn timers: one frame per second while agents are on screen
        let second = now_ms() / 1000;
        self.ctx.visible_area(Kind::Agents).is_some() && std::mem::replace(&mut self.shown_second, second) != second
    }

    fn handle_command_line(&mut self, ctx: &FeatureCtx) {
        let args = ctx.args();
        if ctx.is_demo() {
            return;
        }
        for (agent, connect) in [(Agent::Claude, args.connect_claude), (Agent::Codex, args.connect_codex)] {
            // failures are logged with the file's path inside
            if args.disconnect_all {
                _ = connections::disconnect(ctx, agent);
            } else if connect {
                _ = connections::connect(ctx, agent);
            }
        }
    }

    fn start(&mut self, ctx: &FeatureCtx) {
        self.running = true;
        let chat = ctx.paths().chat_workspace.to_string_lossy().into_owned();
        self.hub.ignore_cwd(&chat); // the island's own chat runs there
        let poster = ctx.poster();
        let mut watcher = Watcher::new(&ctx.paths().codex_home, now_ms(), move |e| poster.post_feature::<AgentsFeature>(move |f, ctx| f.inbound(Inbound::File(e), ctx)));
        watcher.ignore_cwd(&chat);
        self.watcher = Some(watcher.spawn());
        Connections::get(ctx).sync_port(ctx);
        self.sync();
    }

    fn stop(&mut self, _ctx: &FeatureCtx) {
        self.running = false;
        if let Some(stop) = self.watcher.take() {
            stop.store(true, Ordering::Relaxed);
        }
        for id in std::mem::take(&mut self.pending_ids) {
            self.hub.resolve(id, Decision::Terminal);
        }
        self.hub = Hub::default();
        self.rows.clear();
    }

    fn demo(&mut self, ctx: &FeatureCtx, scenario: &str) {
        if !matches!(scenario, "agents" | "agents-compact" | "permission" | "done" | "bubble") {
            return;
        }
        self.hub = Self::demo_hub(scenario);
        let peeks = self.hub.drain_peeks();
        let mut h = ctx.hub();
        h.set_presence(Kind::Agents, if scenario == "bubble" { priority::AGENT_DONE } else { self.hub.presence() });
        if scenario == "agents" {
            h.request_page(Kind::Agents);
            h.set_pinned(Kind::Agents, true);
        }
        // the hub's own peeks, held on screen for the shot (seeding the list is quiet, as in C#)
        for op in peeks.into_iter().filter(|_| matches!(scenario, "permission" | "done")) {
            if let PeekOp::Show { key, payload, priority, .. } = op {
                h.request_peek(PeekRequest { kind: Kind::Agents, key, duration: Duration::ZERO, sticky: true, priority, payload: PeekPayload::new(payload) });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::hooks::tests::{temp, TOKEN};
    use crate::app::args::AppArgs;
    use crate::app::paths::AppPaths;
    use crate::app::settings::{AppSettings, SettingsStore};
    use crate::app::ui_thread::Poster;
    use std::io::Write;
    use std::net::{Ipv4Addr, TcpListener, TcpStream};

    #[test]
    fn next_ask_gets_the_approval_timeout_changed_in_the_settings() {
        let dir = temp("approval-timeout");
        let paths = AppPaths::new(Some(&dir), Some(&dir.join("claude.json")), Some(&dir.join("codex")));
        let store = SettingsStore::new(paths.settings_file.clone());
        let (poster, _jobs) = Poster::channel();
        let ctx = FeatureCtx::new(paths, AppArgs::default(), AppSettings::default(), store, poster);
        let mut f = AgentsFeature::new(&ctx);
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = mpsc::channel::<Inbound>();
        server::serve_on(listener, TOKEN.into(), Link::new(move |m| _ = tx.send(m)), approval_timeout(&ctx));
        // seconds the island shows the buttons for one PermissionRequest
        let window = || {
            let body = r#"{"session_id":"s-1","cwd":"C:/dev","hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"npm test"}}"#;
            let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
            write!(s, "POST /di-hook/claude/{TOKEN} HTTP/1.1\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
            loop {
                if let Inbound::Ask { deadline, answer, .. } = rx.recv_timeout(Duration::from_secs(5)).unwrap() {
                    _ = answer.send(Decision::Terminal);
                    return (deadline - Instant::now()).as_secs_f64().round() as u64;
                }
            }
        };
        assert_eq!(window(), 60);
        for (set, want) in [(120, 120), (1000, 300), (5, 15)] {
            ctx.update_settings(|s| s.approval_timeout_sec = set);
            f.tick(Instant::now());
            assert_eq!(window(), want, "approval_timeout_sec = {set}");
        }
    }

    #[test]
    fn compact_hugs_a_short_name_and_stops_growing_at_a_long_one() {
        let dir = temp("compact-width");
        let paths = AppPaths::new(Some(&dir), Some(&dir.join("claude.json")), Some(&dir.join("codex")));
        let store = SettingsStore::new(paths.settings_file.clone());
        let (poster, _jobs) = Poster::channel();
        let mut f = AgentsFeature::new(&FeatureCtx::new(paths, AppArgs::default(), AppSettings::default(), store, poster));
        let mut width = |name: &str, ago_s: i64| {
            f.hub = Hub::default();
            let at = now_ms() - ago_s * 1000;
            f.hub.apply(Event { provider: Provider::Claude, session: "s".into(), kind: EventKind::PromptSubmitted, at, cwd: Some(format!("C:\\{name}")), tool: None, action: None, message: None });
            f.compact_width()
        };
        let short = width("api", 32);
        assert!(short < 160.0, "no hole in the middle: {short}");
        assert_eq!(short, width("api", 41), "steady from second to second");
        assert!(width("Vizrano-ai-flow", 32) > short);
        let long = width(&"w".repeat(40), 32);
        assert_eq!(long, width(&"w".repeat(80), 32), "a long name is cut");
        assert!(long < 320.0);
    }

    fn shown_at_t0() -> (FullClick, Instant) {
        let t0 = Instant::now();
        let mut c = FullClick::default();
        c.shown(t0);
        (c, t0)
    }

    fn at(t0: Instant, ms: u64) -> Instant {
        t0 + Duration::from_millis(ms)
    }

    // ───────── FullClickTests ─────────

    #[test]
    fn full_click_after_the_delay_answers_once() {
        let (mut c, t0) = shown_at_t0();
        assert!(c.press(at(t0, 400)));
        assert!(c.release(true));
        assert!(!c.release(true), "a second lone release is not another click");
    }

    #[test]
    fn release_without_a_press_on_the_button_never_answers() {
        assert!(!shown_at_t0().0.release(true)); // press on «Отклонить» or on the peek, release over «Разрешить»
    }

    #[test]
    fn press_right_after_the_button_appeared_does_not_count() {
        let (mut c, t0) = shown_at_t0();
        assert!(!c.press(t0), "appeared under the cursor in the same frame");
        assert!(!c.press(at(t0, 399)));
        assert!(!c.release(true));
    }

    #[test]
    fn button_not_shown_yet_cannot_be_pressed() {
        let mut c = FullClick::default();
        assert!(!c.press(at(Instant::now(), 10_000)));
        assert!(!c.release(true));
    }

    #[test]
    fn release_outside_the_button_cancels() {
        let (mut c, t0) = shown_at_t0();
        assert!(c.press(at(t0, 500)));
        assert!(!c.release(false));
    }

    #[test]
    fn lost_capture_or_a_hide_between_press_and_release_cancels() {
        let (mut c, t0) = shown_at_t0();
        c.press(at(t0, 500));
        c.cancel();
        assert!(!c.release(true));
        c.press(at(t0, 600));
        c.hidden(); // request answered elsewhere, buttons collapsed
        c.shown(at(t0, 700)); // the next request's buttons
        assert!(!c.release(true));
        assert!(!c.press(at(t0, 800)), "its own 0.4 s count starts again");
    }

    // ───────── GlyphMotionTests ─────────

    #[test]
    fn glyph_turns_in_six_seconds_and_breathes_between_0_9_and_1() {
        for (t, angle, scale) in [(0.0, 0.0, 0.9), (0.6, 36.0, 1.0), (1.2, 72.0, 0.9), (6.0, 0.0, 0.9)] {
            let (a, s) = glyph_motion(t);
            assert!((a - angle).abs() < 1e-6 && (s - scale).abs() < 1e-6, "{t}: {a} {s}");
        }
    }
}
