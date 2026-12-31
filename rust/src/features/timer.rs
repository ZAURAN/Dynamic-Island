//! Таймер: quick 1/5/10/25/45 min or «Своё время» (typed, −/+ or the wheel; remembered), then pause, ±1 min, reset; a ring and the time left in the compact view; on the end a
//! sticky peek that pulses the island, glows and rings every 3 s until a click (at most 30 s). C# `TimerFeature`.

use super::{priority, Area, Feature, FeatureCtx, Key, Kind, PeekPayload, PeekRequest, Pointer, PointerKind};
use crate::app::settings::MAX_TIMER_MINUTES;
use crate::ui::render::{scale_about, Draw, Font, Rect, Rgba};
use crate::ui::widgets::{self, BLACK, BUTTON_FILL, BUTTON_FILL_ON, ORANGE, SECONDARY, TERTIARY, WHITE};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_BACK, VK_ESCAPE, VK_RETURN};

/// Countdown driven by the caller's clock (`now` on every call). C# `TimerModel`.
#[derive(Clone, Copy, Debug, Default)]
pub struct TimerModel {
    state: State,
    duration: Duration,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum State {
    #[default]
    Idle,
    Running { end: Instant },
    Paused { left: Duration },
    Finished,
}

impl TimerModel {
    /// The length of the current countdown; grows with `add`. Zero when idle.
    pub fn duration(&self) -> Duration {
        self.duration
    }

    /// The state as of `now`: a running countdown past its end is finished.
    fn at(&self, now: Instant) -> State {
        match self.state {
            State::Running { end } if end <= now => State::Finished,
            s => s,
        }
    }

    pub fn remaining(&self, now: Instant) -> Duration {
        match self.at(now) {
            State::Running { end } => end - now,
            State::Paused { left } => left,
            _ => Duration::ZERO,
        }
    }

    pub fn is_running(&self, now: Instant) -> bool {
        matches!(self.at(now), State::Running { .. })
    }

    pub fn is_finished(&self, now: Instant) -> bool {
        self.at(now) == State::Finished
    }

    pub fn start(&mut self, duration: Duration, now: Instant) {
        if duration.is_zero() {
            return self.reset();
        }
        self.duration = duration;
        self.state = State::Running { end: now + duration };
    }

    pub fn pause(&mut self, now: Instant) {
        if let State::Running { end } = self.at(now) {
            self.state = State::Paused { left: end - now };
        }
    }

    pub fn resume(&mut self, now: Instant) {
        if let State::Paused { left } = self.at(now) {
            self.state = State::Running { end: now + left };
        }
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Shifts the time left by `delta_secs` (clamped at 0; reaching 0 finishes it). Ignored when idle or finished.
    pub fn add(&mut self, delta_secs: i64, now: Instant) {
        let state = self.at(now);
        if matches!(state, State::Idle | State::Finished) {
            self.state = state;
            return;
        }
        let delta = Duration::from_secs(delta_secs.unsigned_abs());
        let shift = |d: Duration| if delta_secs >= 0 { d + delta } else { d.saturating_sub(delta) };
        let left = shift(self.remaining(now));
        self.duration = shift(self.duration).max(left);
        self.state = match state {
            _ if left.is_zero() => State::Finished,
            State::Running { .. } => State::Running { end: now + left },
            _ => State::Paused { left },
        };
    }
}

/// `m:ss`, `h:mm:ss` from an hour; a started second counts (ceiling), so 0:00 means done. C# `TimerViewModel.Format`.
pub fn format(t: Duration) -> String {
    let s = t.as_millis().div_ceil(1000) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// «5 мин» for whole minutes, else the clock form (the peek subtitle).
fn describe(d: Duration) -> String {
    if d >= MINUTE && d.as_millis() % 60_000 == 0 {
        format!("{} мин", d.as_secs() / 60)
    } else {
        format(d)
    }
}

const MINUTE: Duration = Duration::from_secs(60);
const PEEK_KEY: &str = "timer-finished";
const RING_EVERY: Duration = Duration::from_secs(3);
const GIVE_UP_AFTER: Duration = Duration::from_secs(30);
const PAGE_H: f64 = 120.0;
const PRESETS: [u64; 5] = [1, 5, 10, 25, 45];
const ICON_PLAY: &str = "\u{E768}";
const ICON_PAUSE: &str = "\u{E769}";
const ICON_LESS: &str = "\u{E738}";
const ICON_MORE: &str = "\u{E710}";
const ICON_BELL: &str = "\u{EA8F}";

/// The column right of the ring.
const COL_X: f64 = 124.0;
const COL_W: f64 = 396.0;
const ROW_H: f64 = 32.0;
const GAP: f64 = 8.0;
const TOP: f64 = (PAGE_H - 95.0) / 2.0;
const CONTROLS_Y: f64 = TOP + 63.0;
const ORANGE_ON: Rgba = (1.0, 0.7, 0.2, 1.0);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Button {
    Preset(u64),
    Less,
    Field,
    More,
    Start,
    PlayPause,
    Minus,
    Plus,
    Reset,
    Again,
    Done,
}

/// `widths` laid out from the column's left edge, `GAP` apart.
fn row(y: f64, items: &[(Button, f64)]) -> Vec<(Button, Rect)> {
    let mut x = COL_X;
    let place = |&(b, w): &(Button, f64)| {
        let r = Rect::new(x, y, w, ROW_H);
        x += w + GAP;
        (b, r)
    };
    items.iter().map(place).collect()
}

/// «14:35»: the wall clock `left` from `(hour, minute, second)`.
fn ends_at((h, m, s): (u16, u16, u16), left: Duration) -> String {
    let t = (h as u64 * 3600 + m as u64 * 60 + s as u64 + left.as_millis().div_ceil(1000) as u64) / 60;
    format!("{}:{:02}", t / 60 % 24, t % 60)
}

pub struct TimerFeature {
    ctx: FeatureCtx,
    model: TimerModel,
    /// Demo only: pretend this much time has passed.
    skew: Duration,
    finished_at: Option<Instant>,
    last_ring: Option<Instant>,
    hover: Option<Button>,
    /// «Своё время» in minutes.
    picked: u32,
    /// The digits typed into the field while it holds the keyboard; empty = `picked` still stands.
    edit: Option<String>,
    blink_from: Instant,
    /// Wheel travel short of a notch.
    wheel: f64,
    /// What the last frame showed; a new second = a new frame.
    shown: String,
}

impl TimerFeature {
    pub fn new(ctx: &FeatureCtx) -> Self {
        Self { ctx: ctx.clone(), model: TimerModel::default(), skew: Duration::ZERO, finished_at: None, last_ring: None, hover: None, picked: ctx.settings().timer_minutes, edit: None, blink_from: Instant::now(), wheel: 0.0, shown: String::new() }
    }

    fn now(&self) -> Instant {
        Instant::now() + self.skew
    }

    /// The page's buttons in page coordinates; each state shows only what works in it.
    fn buttons(&self) -> Vec<(Button, Rect)> {
        use Button::*;
        let now = self.now();
        if self.model.is_finished(now) {
            return row(CONTROLS_Y, &[(Again, 194.0), (Done, 194.0)]);
        }
        if self.has_timer(now) {
            return row(CONTROLS_Y, &[(PlayPause, 140.0), (Minus, 76.0), (Plus, 76.0), (Reset, 80.0)]);
        }
        let mut out = row(TOP, &PRESETS.map(|m| (Preset(m), (COL_W - 4.0 * GAP) / 5.0)));
        out.extend(row(CONTROLS_Y, &[(Less, ROW_H), (Field, 96.0), (More, ROW_H), (Start, 212.0)]));
        out
    }

    fn button_at(&self, p: super::Point) -> Option<Button> {
        self.buttons().into_iter().find(|(_, r)| r.contains_pt(p)).map(|(b, _)| b)
    }

    /// «Своё время» as shown: what is typed, else what was picked.
    fn minutes(&self) -> u32 {
        self.edit.as_deref().and_then(|t| t.parse::<u32>().ok()).map_or(self.picked, |m| m.clamp(1, MAX_TIMER_MINUTES))
    }

    /// Takes the typed digits and gives the keyboard back.
    fn end_edit(&mut self) {
        self.picked = self.minutes();
        self.edit = None;
    }

    fn step(&mut self, by: i32) {
        self.end_edit();
        self.picked = self.picked.saturating_add_signed(by).clamp(1, MAX_TIMER_MINUTES);
    }

    fn start_custom(&mut self) {
        self.end_edit();
        let m = self.picked;
        if self.ctx.settings().timer_minutes != m {
            self.ctx.update_settings(|s| s.timer_minutes = m);
        }
        self.start_timer(MINUTE * m);
    }

    fn caret_on(&self) -> bool {
        self.edit.is_some() && self.blink_from.elapsed().as_millis() / 530 % 2 == 0
    }

    fn start_timer(&mut self, d: Duration) {
        self.edit = None;
        self.finished_at = None;
        self.ctx.hub().dismiss_peek(PEEK_KEY);
        self.model.start(d, self.now());
        self.refresh();
    }

    fn toggle_pause(&mut self) {
        let now = self.now();
        if self.model.is_running(now) {
            self.model.pause(now);
        } else if self.paused(now) {
            self.model.resume(now);
        }
        self.refresh();
    }

    fn add(&mut self, secs: i64) {
        self.model.add(secs, self.now());
        self.refresh();
    }

    /// Back to idle; also what a click on the finished peek does.
    fn reset(&mut self) {
        self.finished_at = None;
        self.model.reset();
        self.ctx.hub().dismiss_peek(PEEK_KEY);
        self.refresh();
    }

    fn paused(&self, now: Instant) -> bool {
        !self.model.is_running(now) && !self.model.is_finished(now) && !self.model.remaining(now).is_zero()
    }

    fn has_timer(&self, now: Instant) -> bool {
        self.model.is_running(now) || self.model.is_finished(now) || self.paused(now)
    }

    /// Model → presence, the end peek, the pulse and the sound. Cheap, idempotent; every tick.
    fn refresh(&mut self) {
        let now = self.now();
        if self.model.is_finished(now) {
            match (self.finished_at, self.last_ring) {
                (None, _) => {
                    (self.finished_at, self.last_ring) = (Some(now), Some(now));
                    self.alert();
                    let payload = PeekPayload::new(self.model.duration());
                    self.ctx.hub().request_peek(PeekRequest { kind: Kind::Timer, key: PEEK_KEY.into(), duration: GIVE_UP_AFTER, sticky: true, priority: priority::TIMER_FINISHED, payload });
                }
                (Some(at), _) if now - at >= GIVE_UP_AFTER => return self.reset(),
                (_, Some(rang)) if now - rang >= RING_EVERY => {
                    self.last_ring = Some(now);
                    self.alert();
                }
                _ => {}
            }
        }
        let p = if self.model.is_finished(now) {
            priority::TIMER_FINISHED
        } else if self.model.is_running(now) || self.paused(now) {
            priority::TIMER_RUNNING
        } else {
            priority::NONE
        };
        self.ctx.hub().set_presence(Kind::Timer, p);
    }

    /// The chime (the system «Exclamation», silent in demos) and the island's orange swell.
    fn alert(&self) {
        if !self.ctx.is_demo() {
            unsafe { _ = PlaySoundW(w!("SystemExclamation"), None, SND_ALIAS | SND_ASYNC | SND_NODEFAULT) };
        }
        self.ctx.hub().pulse();
    }

    fn progress(&self, now: Instant) -> f64 {
        if self.model.is_finished(now) {
            return 1.0;
        }
        let d = self.model.duration();
        if d.is_zero() {
            0.0
        } else {
            (self.model.remaining(now).as_secs_f64() / d.as_secs_f64()).clamp(0.0, 1.0)
        }
    }

    fn click(&mut self, b: Button) {
        match b {
            Button::Preset(m) => self.start_timer(Duration::from_secs(m * 60)),
            Button::Less => self.step(-1),
            Button::More => self.step(1),
            Button::Field => {
                self.edit.get_or_insert_default();
                self.blink_from = Instant::now();
            }
            Button::Start => self.start_custom(),
            Button::PlayPause => self.toggle_pause(),
            Button::Minus => self.add(-60),
            Button::Plus => self.add(60),
            Button::Reset | Button::Done => self.reset(),
            Button::Again => self.start_timer(self.model.duration()),
        }
    }
}

/// A progress ring of `size` centered on `c`: track, then the filled arc clockwise from 12 o'clock with round caps.
fn ring(d: &Draw, c: (f64, f64), size: f64, thickness: f64, value: f64) {
    let r = (size - thickness) / 2.0;
    d.stroke_round(Rect::new(c.0 - r, c.1 - r, 2.0 * r, 2.0 * r), r, thickness, BUTTON_FILL);
    let v = value.clamp(0.0, 1.0);
    if v <= 0.0 {
        return;
    }
    if v >= 0.9999 {
        d.stroke_round(Rect::new(c.0 - r, c.1 - r, 2.0 * r, 2.0 * r), r, thickness, ORANGE);
        return;
    }
    // an annular sector on the 24-unit grid of `Draw::path`: outer edge forward, inner edge back
    let k = 24.0 / size;
    let (outer, inner) = ((r + thickness / 2.0) * k, (r - thickness / 2.0) * k);
    let steps = (v * 96.0).ceil().max(2.0) as usize;
    let at = |radius: f64, i: usize| {
        let a = v * std::f64::consts::TAU * i as f64 / steps as f64;
        format!("{:.3} {:.3}", 12.0 + radius * a.sin(), 12.0 - radius * a.cos())
    };
    let mut svg = format!("M {}", at(outer, 0));
    (1..=steps).for_each(|i| svg += &format!(" L {}", at(outer, i)));
    (0..=steps).rev().for_each(|i| svg += &format!(" L {}", at(inner, i)));
    svg += " Z";
    d.path(&svg, c, size, 0.0, ORANGE);
    for a in [0.0, v * std::f64::consts::TAU] {
        let (x, y) = (c.0 + r * a.sin(), c.1 - r * a.cos());
        d.round(Rect::new(x - thickness / 2.0, y - thickness / 2.0, thickness, thickness), thickness / 2.0, ORANGE);
    }
}

/// `s` in `font` scaled by `k`, centered in `r` (the 24-DIP time on the page).
fn text_scaled(d: &mut Draw, s: &str, font: Font, k: f64, r: Rect, c: Rgba) {
    let base = d.base();
    let (ox, oy) = d.origin();
    let (cx, cy) = (r.x + r.w / 2.0, r.cy());
    d.set_base(scale_about(k, ox + cx, oy + cy) * base);
    let (w, h) = (d.text_width(s, font) + 1.0, r.h / k);
    d.text(s, font, Rect::new(cx - w / 2.0, cy - h / 2.0, w, h), c);
    d.set_base(base);
}

/// A 32-DIP pill with a centered label, an icon before it if any; `primary` = orange with black text.
fn chip(d: &Draw, r: Rect, icon: Option<&str>, label: &str, hover: bool, primary: bool) {
    let (fill, fg) = match (primary, hover) {
        (true, false) => (ORANGE, BLACK),
        (true, true) => (ORANGE_ON, BLACK),
        (false, false) => (BUTTON_FILL, WHITE),
        (false, true) => (BUTTON_FILL_ON, WHITE),
    };
    d.round(r, r.h / 2.0, fill);
    let (w, lead) = (d.text_width(label, Font::Compact), if icon.is_none() { 0.0 } else if label.is_empty() { 14.0 } else { 20.0 });
    let x = r.x + (r.w - w - lead) / 2.0;
    if let Some(glyph) = icon {
        d.icon(glyph, 13.0, Rect::new(x, r.y, 14.0, r.h), fg);
    }
    d.text(label, Font::Compact, Rect::new(x + lead, r.y, w + 1.0, r.h), fg);
}

impl TimerFeature {
    /// «15 мин» in an outlined field; while typing, the caret after the digits (the old value stays dim until the first one).
    fn draw_field(&self, d: &Draw, r: Rect, hover: bool) {
        let editing = self.edit.is_some();
        let edge = if editing { ORANGE } else if hover { SECONDARY } else { TERTIARY };
        d.stroke_round(Rect::new(r.x + 0.75, r.y + 0.75, r.w - 1.5, r.h - 1.5), r.h / 2.0 - 0.75, 1.5, edge);
        let typed = self.edit.as_deref().unwrap_or_default();
        let digits = if typed.is_empty() { self.picked.to_string() } else { typed.to_string() };
        let (dw, uw) = (d.text_width(&digits, Font::Compact), d.text_width("мин", Font::Compact));
        let x = r.x + (r.w - dw - 5.0 - uw) / 2.0;
        d.text(&digits, Font::Compact, Rect::new(x, r.y, dw + 1.0, r.h), if editing && typed.is_empty() { TERTIARY } else { WHITE });
        d.text("мин", Font::Compact, Rect::new(x + dw + 5.0, r.y, uw + 1.0, r.h), if editing { SECONDARY } else { WHITE });
        if self.caret_on() {
            let cx = if typed.is_empty() { x - 2.0 } else { x + dw + 1.0 };
            d.round(Rect::new(cx, r.cy() - 8.0, 1.5, 16.0), 0.75, WHITE);
        }
    }
}

impl Feature for TimerFeature {
    fn kind(&self) -> Kind {
        Kind::Timer
    }

    fn title(&self) -> &'static str {
        "Таймер"
    }

    fn glyph(&self) -> &'static str {
        "\u{E916}"
    }

    fn has_page(&self) -> bool {
        true
    }

    fn compact_width(&self) -> f64 {
        140.0
    }

    fn page_height(&self) -> f64 {
        PAGE_H
    }

    fn draw_compact(&mut self, d: &mut Draw, left: Rect, right: Rect) {
        let now = self.now();
        ring(d, (left.x + 12.0 + 10.0, left.cy()), 20.0, 3.0, self.progress(now));
        let text = format(self.model.remaining(now));
        let w = d.text_width(&text, Font::Compact) + 1.0;
        d.text(&text, Font::Compact, Rect::new(right.right() - 12.0 - w, right.y, w, right.h), WHITE);
    }

    fn draw_peek(&mut self, d: &mut Draw, r: Rect, payload: &PeekPayload) {
        let cy = r.cy();
        let badge = Rect::new(r.x + 18.0, cy - 22.0, 44.0, 44.0);
        widgets::circle(d, badge.x, cy, 44.0);
        d.icon(ICON_BELL, 44.0 * 0.45, badge, ORANGE);
        let length = payload.get::<Duration>().map(|&l| describe(l)).unwrap_or_default();
        widgets::peek_texts(d, r.x + 74.0, r.right(), cy, "Время вышло", &format!("Таймер · {length}"), SECONDARY);
    }

    fn draw_page(&mut self, d: &mut Draw, r: Rect) {
        let now = self.now();
        let (has, finished, running) = (self.has_timer(now), self.model.is_finished(now), self.model.is_running(now));
        let top = r.y + (r.h - 104.0) / 2.0;
        ring(d, (r.x + 52.0, top + 52.0), 104.0, 6.0, self.progress(now));
        let time = format(if has { self.model.remaining(now) } else { MINUTE * self.minutes() });
        let k = (24.0 / 13.0_f64).min(82.0 / d.text_width(&time, Font::Compact)); // hours still fit the ring
        text_scaled(d, &time, Font::Compact, k, Rect::new(r.x, top, 104.0, 104.0), WHITE);
        let x = r.x + COL_X;
        if has {
            let length = format!("Таймер на {}", describe(self.model.duration()));
            let (title, sub) = if finished {
                ("Время вышло".to_string(), length)
            } else if running {
                let t = unsafe { GetLocalTime() };
                (length, format!("Закончится в {}", ends_at((t.wHour, t.wMinute, t.wSecond), self.model.remaining(now))))
            } else {
                ("Пауза".to_string(), length)
            };
            d.text(&title, Font::Title, Rect::new(x, r.y + TOP, COL_W, 24.0), WHITE);
            d.text(&sub, Font::PeekSub, Rect::new(x, r.y + TOP + 26.0, COL_W, 20.0), SECONDARY);
        } else {
            d.text("Своё время", Font::Caption, Rect::new(x, r.y + TOP + 42.0, COL_W, 15.0), SECONDARY);
        }
        for (b, br) in self.buttons() {
            let br = Rect { x: r.x + br.x, y: r.y + br.y, ..br };
            let hover = self.hover == Some(b);
            match b {
                Button::Preset(m) => chip(d, br, None, &format!("{m} мин"), hover, false),
                Button::Less => chip(d, br, Some(ICON_LESS), "", hover, false),
                Button::More => chip(d, br, Some(ICON_MORE), "", hover, false),
                Button::Field => self.draw_field(d, br, hover),
                Button::Start => chip(d, br, Some(ICON_PLAY), "Старт", hover, true),
                Button::PlayPause if running => chip(d, br, Some(ICON_PAUSE), "Пауза", hover, true),
                Button::PlayPause => chip(d, br, Some(ICON_PLAY), "Продолжить", hover, true),
                Button::Minus => chip(d, br, None, "−1 мин", hover, false),
                Button::Plus => chip(d, br, None, "+1 мин", hover, false),
                Button::Reset => chip(d, br, None, "Сброс", hover, false),
                Button::Again => chip(d, br, None, "Повторить", hover, true),
                Button::Done => chip(d, br, None, "Готово", hover, false),
            }
        }
    }

    fn draw_bubble(&mut self, d: &mut Draw, r: Rect) {
        d.icon(self.glyph(), 15.0, r, ORANGE);
    }

    fn on_pointer(&mut self, ev: &Pointer, area: Area) -> bool {
        match (area, ev.kind) {
            (Area::Peek, PointerKind::Up) => {
                self.reset();
                true
            }
            (Area::Page, PointerKind::Move) => {
                self.hover = self.button_at(ev.pos);
                false
            }
            (Area::Page, PointerKind::Leave) => {
                self.hover = None;
                false
            }
            (Area::Page, PointerKind::Up) => match self.button_at(ev.pos) {
                Some(b) => {
                    self.click(b);
                    true
                }
                None => {
                    self.end_edit();
                    false
                }
            },
            // over the ring or the field: a notch = a minute
            (Area::Page, PointerKind::Wheel(delta)) if !self.has_timer(self.now()) && (ev.pos.x < COL_X || self.button_at(ev.pos) == Some(Button::Field)) => {
                self.wheel += delta;
                let notches = (self.wheel / 120.0).trunc();
                self.wheel -= notches * 120.0;
                self.step(notches as i32);
                true
            }
            _ => false,
        }
    }

    fn on_key(&mut self, ev: &Key) -> bool {
        let Some(typed) = self.edit.as_mut() else { return false };
        self.blink_from = Instant::now();
        match *ev {
            Key::Char(c) if c.is_ascii_digit() && typed.len() < 3 => typed.push(c),
            Key::Char(_) => {}
            Key::Down { vk, .. } if vk == VK_BACK.0 => _ = typed.pop(),
            Key::Down { vk, .. } if vk == VK_RETURN.0 => self.start_custom(),
            Key::Down { vk, .. } if vk == VK_ESCAPE.0 => self.edit = None, // the old value; the island stays open
            _ => return false,
        }
        true
    }

    fn wants_focus(&self) -> bool {
        self.edit.is_some()
    }

    fn on_blur(&mut self) {
        self.end_edit();
    }

    fn tick(&mut self, _now: Instant) -> bool {
        self.refresh();
        if self.edit.is_some() && self.ctx.visible_area(Kind::Timer) != Some(Area::Page) {
            self.end_edit(); // another tab or the island collapsed: give the keyboard back
        }
        let now = self.now();
        let text = format!("{}{}", format(self.model.remaining(now)), self.caret_on());
        let changed = text != self.shown;
        self.shown = text;
        // the badge glow is a loop: frames while the end peek is on screen
        changed || (self.model.is_finished(now) && self.ctx.visible_area(Kind::Timer) == Some(Area::Peek))
    }

    fn start(&mut self, _ctx: &FeatureCtx) {
        self.refresh();
    }

    fn stop(&mut self, _ctx: &FeatureCtx) {
        self.end_edit();
        self.reset();
    }

    fn demo(&mut self, ctx: &FeatureCtx, scenario: &str) {
        if !scenario.starts_with("timer") {
            return;
        }
        self.skew = Duration::ZERO; // a second pass (tour) starts from the real clock
        if matches!(scenario, "timer-idle" | "timer-edit" | "timer-long" | "timer-paused" | "timer-over") {
            match scenario {
                "timer-edit" => self.edit = Some("90".into()),
                "timer-long" => self.picked = MAX_TIMER_MINUTES,
                "timer-paused" => {
                    self.start_timer(25 * MINUTE);
                    self.toggle_pause();
                }
                "timer-over" => {
                    self.start_timer(5 * MINUTE);
                    self.skew = 5 * MINUTE;
                }
                _ => {}
            }
            let mut hub = ctx.hub();
            hub.request_page(Kind::Timer);
            hub.set_pinned(Kind::Timer, true);
        }
        match scenario {
            "timer" | "timer-expanded" => {
                self.start_timer(25 * MINUTE);
                self.skew = 25 * MINUTE - Duration::from_secs(12 * 60 + 34); // shows 12:34
                self.refresh();
                if scenario == "timer-expanded" {
                    let mut hub = ctx.hub();
                    hub.request_page(Kind::Timer);
                    hub.set_pinned(Kind::Timer, true);
                }
            }
            "timer-done" => {
                self.start_timer(5 * MINUTE);
                self.skew = 5 * MINUTE;
                self.refresh();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// C# `TimerModelTests`: a fake clock moved by hand.
    struct Clock {
        t: Instant,
        m: TimerModel,
    }

    impl Clock {
        fn new() -> Self {
            Self { t: Instant::now(), m: TimerModel::default() }
        }
        fn wait(&mut self, secs: u64) {
            self.t += Duration::from_secs(secs);
        }
        fn left(&self) -> Duration {
            self.m.remaining(self.t)
        }
        fn running(&self) -> bool {
            self.m.is_running(self.t)
        }
        fn finished(&self) -> bool {
            self.m.is_finished(self.t)
        }
    }

    const MIN: Duration = Duration::from_secs(60);

    #[test]
    fn idle_before_start() {
        let c = Clock::new();
        assert!(!c.running() && !c.finished());
        assert_eq!(c.left(), Duration::ZERO);
    }

    #[test]
    fn start_counts_down_with_the_clock() {
        let mut c = Clock::new();
        c.m.start(5 * MIN, c.t);
        c.wait(75);
        assert!(c.running());
        assert_eq!(c.left(), Duration::from_secs(225));
        assert_eq!(c.m.duration(), 5 * MIN);
    }

    #[test]
    fn pause_freezes_and_resume_continues_from_the_same_point() {
        let mut c = Clock::new();
        c.m.start(5 * MIN, c.t);
        c.wait(60);
        c.m.pause(c.t);
        c.wait(600);
        assert!(!c.running() && !c.finished());
        assert_eq!(c.left(), 4 * MIN);
        c.m.resume(c.t);
        c.wait(30);
        assert!(c.running());
        assert_eq!(c.left(), Duration::from_secs(210));
    }

    #[test]
    fn finishes_exactly_when_time_is_up_and_stays_at_zero() {
        let mut c = Clock::new();
        c.m.start(MIN, c.t);
        c.wait(59);
        assert!(!c.finished());
        c.wait(1);
        assert!(c.finished() && !c.running());
        c.wait(500);
        assert_eq!(c.left(), Duration::ZERO);
        assert!(c.finished());
    }

    #[test]
    fn reset_returns_to_idle_even_after_finish() {
        let mut c = Clock::new();
        c.m.start(MIN, c.t);
        c.wait(120);
        c.m.reset();
        assert!(!c.finished() && !c.running());
        assert_eq!(c.left(), Duration::ZERO);
        assert_eq!(c.m.duration(), Duration::ZERO);
    }

    #[test]
    fn add_shifts_remaining_while_running_and_paused() {
        let mut c = Clock::new();
        c.m.start(5 * MIN, c.t);
        c.wait(60);
        c.m.add(60, c.t);
        assert_eq!(c.left(), 5 * MIN);
        c.m.pause(c.t);
        c.m.add(-60, c.t);
        assert_eq!(c.left(), 4 * MIN);
        assert!(!c.running());
    }

    #[test]
    fn add_never_goes_below_zero_and_zero_finishes_a_running_timer() {
        let mut c = Clock::new();
        c.m.start(Duration::from_secs(30), c.t);
        c.m.add(-60, c.t);
        assert_eq!(c.left(), Duration::ZERO);
        assert!(c.finished());
    }

    #[test]
    fn add_on_idle_or_finished_does_nothing() {
        let mut c = Clock::new();
        c.m.add(60, c.t);
        assert_eq!(c.left(), Duration::ZERO);
        c.m.start(Duration::from_secs(1), c.t);
        c.wait(5);
        c.m.add(60, c.t);
        assert!(c.finished());
        assert_eq!(c.left(), Duration::ZERO);
    }

    #[test]
    fn start_again_restarts_from_the_new_duration() {
        let mut c = Clock::new();
        c.m.start(5 * MIN, c.t);
        c.wait(100);
        c.m.start(10 * MIN, c.t);
        assert_eq!(c.left(), 10 * MIN);
        assert!(c.running());
    }

    // ───────── the page ─────────

    use crate::app::{args::AppArgs, paths::AppPaths, settings::SettingsStore, ui_thread::Poster};

    fn feature(name: &str) -> (TimerFeature, FeatureCtx) {
        let data = std::env::temp_dir().join(format!("di-timer-{name}-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&data);
        let paths = AppPaths::new(Some(&data), Some(&data.join("claude.json")), Some(&data.join("codex")));
        let store = SettingsStore::new(data.join("settings.json"));
        let (poster, _rx) = Poster::channel();
        let ctx = FeatureCtx::new(paths, AppArgs::default(), store.load(), store, poster);
        (TimerFeature::new(&ctx), ctx)
    }

    fn press(t: &mut TimerFeature, b: Button) {
        let r = t.buttons().into_iter().find(|x| x.0 == b).unwrap_or_else(|| panic!("{b:?} is not on the page")).1;
        let pos = super::super::Point { x: r.x + r.w / 2.0, y: r.cy() };
        assert!(t.on_pointer(&Pointer { kind: PointerKind::Up, pos }, Area::Page));
    }

    fn key(vk: u16) -> Key {
        Key::Down { vk, ctrl: false, shift: false, alt: false }
    }

    #[test]
    fn a_typed_time_starts_on_enter_and_is_remembered() {
        let (mut t, ctx) = feature("typed");
        press(&mut t, Button::Field);
        assert!(t.wants_focus());
        "9x07".chars().for_each(|c| _ = t.on_key(&Key::Char(c)));
        assert!(t.on_key(&key(VK_BACK.0)));
        assert_eq!(t.minutes(), 90);
        assert!(t.on_key(&key(VK_RETURN.0)));
        assert!(!t.wants_focus(), "the keyboard goes back");
        assert_eq!(t.model.duration(), 90 * MIN);
        assert_eq!(TimerFeature::new(&ctx).picked, 90);
    }

    #[test]
    fn typing_is_cancelled_by_esc_kept_on_blur_and_clamped() {
        let (mut t, _ctx) = feature("edit");
        press(&mut t, Button::Field);
        t.on_key(&Key::Char('7'));
        assert!(t.on_key(&key(VK_ESCAPE.0)), "handled: the island stays open");
        assert_eq!((t.minutes(), t.wants_focus()), (15, false));
        for (typed, minutes) in [("40", 40), ("", 40), ("999", MAX_TIMER_MINUTES), ("0", 1)] {
            press(&mut t, Button::Field);
            typed.chars().for_each(|c| _ = t.on_key(&Key::Char(c)));
            t.on_blur();
            assert_eq!((t.picked, t.wants_focus()), (minutes, false), "{typed}");
        }
        press(&mut t, Button::Less);
        assert_eq!(t.picked, 1, "never below a minute");
        press(&mut t, Button::More);
        assert_eq!(t.picked, 2);
    }

    #[test]
    fn every_state_offers_only_working_buttons_inside_the_page_without_overlaps() {
        let (mut t, _ctx) = feature("states");
        let check = |t: &TimerFeature, want: &[Button]| {
            let all = t.buttons();
            assert!(want.iter().all(|w| all.iter().any(|b| b.0 == *w)), "{want:?} in {all:?}");
            for (i, (b, r)) in all.iter().enumerate() {
                assert!(r.x >= 104.0 && r.right() <= COL_X + COL_W + 0.01 && r.y >= 0.0 && r.bottom() <= PAGE_H, "{b:?} {r:?}");
                assert!(all[i + 1..].iter().all(|(_, o)| o.x >= r.right() || o.right() <= r.x || o.y >= r.bottom()), "{b:?} overlaps");
            }
            all.len()
        };
        assert_eq!(check(&t, &[Button::Preset(45), Button::Start]), 9);
        press(&mut t, Button::Preset(5));
        assert_eq!(check(&t, &[Button::PlayPause, Button::Minus, Button::Plus, Button::Reset]), 4);
        press(&mut t, Button::PlayPause);
        assert!(t.paused(t.now()));
        press(&mut t, Button::PlayPause);
        t.skew = 6 * MIN;
        assert_eq!(check(&t, &[Button::Again, Button::Done]), 2);
        press(&mut t, Button::Again);
        assert!(t.model.is_running(t.now()) && t.model.duration() == 5 * MIN);
        press(&mut t, Button::Reset);
        assert_eq!(check(&t, &[Button::Start]), 9);
    }

    #[test]
    fn the_end_time_rolls_over_midnight() {
        assert_eq!(ends_at((14, 10, 0), 25 * MIN), "14:35");
        assert_eq!(ends_at((23, 50, 30), 15 * MIN), "0:05");
    }
}
