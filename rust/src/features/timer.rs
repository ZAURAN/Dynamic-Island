//! Таймер: quick 1/5/10/25/45 min, ±1 min, pause, reset; a ring and the time left in the compact view; on the end a
//! sticky peek that pulses the island, glows and rings every 3 s until a click (at most 30 s). C# `TimerFeature`.

use super::{priority, Area, Feature, FeatureCtx, Kind, PeekPayload, PeekRequest, Pointer, PointerKind};
use crate::ui::render::{scale_about, Draw, Font, Rect, Rgba};
use crate::ui::widgets::{self, BUTTON_FILL, BUTTON_FILL_ON, ORANGE, SECONDARY, WHITE};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT};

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
const PAGE_H: f64 = 112.0;
const PRESETS: [u64; 5] = [1, 5, 10, 25, 45];
const ICON_PLAY: &str = "\u{E768}";
const ICON_PAUSE: &str = "\u{E769}";
const ICON_RESET: &str = "\u{E71A}";
const ICON_BELL: &str = "\u{EA8F}";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Button {
    Preset(u64),
    Minus,
    PlayPause,
    Reset,
    Plus,
}

/// The page's buttons in page coordinates: presets row, then −1 · play · reset · +1 (C# grid: 112 ring column).
fn buttons() -> Vec<(Button, Rect)> {
    let (x0, top) = (112.0, (PAGE_H - 97.0) / 2.0);
    let (presets_y, controls_y) = (top + 15.0 + 8.0, top + 15.0 + 8.0 + 32.0 + 10.0);
    let mut out: Vec<(Button, Rect)> = PRESETS.iter().enumerate().map(|(i, &m)| (Button::Preset(m), Rect::new(x0 + i as f64 * 78.0, presets_y, 70.0, 32.0))).collect();
    out.push((Button::Minus, Rect::new(x0, controls_y, 70.0, 32.0)));
    out.push((Button::PlayPause, Rect::new(x0 + 78.0, controls_y, 32.0, 32.0)));
    out.push((Button::Reset, Rect::new(x0 + 118.0, controls_y, 32.0, 32.0)));
    out.push((Button::Plus, Rect::new(x0 + 158.0, controls_y, 70.0, 32.0)));
    out
}

pub struct TimerFeature {
    ctx: FeatureCtx,
    model: TimerModel,
    /// Demo only: pretend this much time has passed.
    skew: Duration,
    finished_at: Option<Instant>,
    last_ring: Option<Instant>,
    hover: Option<Button>,
    /// What the last frame showed; a new second = a new frame.
    shown: String,
}

impl TimerFeature {
    pub fn new(ctx: &FeatureCtx) -> Self {
        Self { ctx: ctx.clone(), model: TimerModel::default(), skew: Duration::ZERO, finished_at: None, last_ring: None, hover: None, shown: String::new() }
    }

    fn now(&self) -> Instant {
        Instant::now() + self.skew
    }

    fn start_timer(&mut self, d: Duration) {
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
        let now = self.now();
        match b {
            Button::Preset(m) => self.start_timer(Duration::from_secs(m * 60)),
            Button::Minus if self.has_timer(now) => self.add(-60),
            Button::Plus if self.has_timer(now) => self.add(60),
            Button::PlayPause if self.model.is_running(now) || self.paused(now) => self.toggle_pause(),
            Button::Reset if self.has_timer(now) => self.reset(),
            _ => {}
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

/// A 32-DIP pill with a centered label (C# `ExtrasUi.Chip`).
fn chip(d: &Draw, r: Rect, label: &str, hover: bool) {
    d.round(r, r.h / 2.0, if hover { BUTTON_FILL_ON } else { BUTTON_FILL });
    let w = d.text_width(label, Font::Compact);
    d.text(label, Font::Compact, Rect::new(r.x + (r.w - w) / 2.0, r.y, w + 1.0, r.h), WHITE);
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
        let top = r.y + (r.h - 104.0) / 2.0;
        ring(d, (r.x + 52.0, top + 52.0), 104.0, 6.0, self.progress(now));
        text_scaled(d, &format(self.model.remaining(now)), Font::Compact, 24.0 / 13.0, Rect::new(r.x, top, 104.0, 104.0), WHITE);
        let status = if self.model.is_finished(now) {
            "Время вышло"
        } else if self.model.is_running(now) {
            "Идёт"
        } else if self.paused(now) {
            "Пауза"
        } else {
            "Выберите время"
        };
        d.text(status, Font::Caption, Rect::new(r.x + 114.0, r.y + (PAGE_H - 97.0) / 2.0, r.w - 114.0, 15.0), SECONDARY);
        let (has, can_toggle) = (self.has_timer(now), self.model.is_running(now) || self.paused(now));
        let alpha = d.alpha;
        for (b, br) in buttons() {
            let br = Rect { x: r.x + br.x, y: r.y + br.y, ..br };
            let hover = self.hover == Some(b);
            let enabled = match b {
                Button::Preset(_) => true,
                Button::PlayPause => can_toggle,
                _ => has,
            };
            d.alpha = if enabled { alpha } else { alpha * 0.35 };
            let hover = hover && enabled;
            match b {
                Button::Preset(m) => chip(d, br, &format!("{m} мин"), hover),
                Button::Minus => chip(d, br, "−1 мин", hover),
                Button::Plus => chip(d, br, "+1 мин", hover),
                Button::PlayPause | Button::Reset => {
                    d.round(br, 16.0, if hover { BUTTON_FILL_ON } else { BUTTON_FILL });
                    let glyph = match b {
                        Button::Reset => ICON_RESET,
                        _ if self.model.is_running(now) => ICON_PAUSE,
                        _ => ICON_PLAY,
                    };
                    d.icon(glyph, 14.0, br, WHITE);
                }
            }
        }
        d.alpha = alpha;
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
                self.hover = buttons().into_iter().find(|(_, r)| r.contains_pt(ev.pos)).map(|(b, _)| b);
                false
            }
            (Area::Page, PointerKind::Leave) => {
                self.hover = None;
                false
            }
            (Area::Page, PointerKind::Up) => match buttons().into_iter().find(|(_, r)| r.contains_pt(ev.pos)) {
                Some((b, _)) => {
                    self.click(b);
                    true
                }
                None => false,
            },
            _ => false,
        }
    }

    fn tick(&mut self, _now: Instant) -> bool {
        self.refresh();
        let now = self.now();
        let text = format(self.model.remaining(now));
        let changed = text != self.shown;
        self.shown = text;
        // the badge glow is a loop: frames while the end peek is on screen
        changed || (self.model.is_finished(now) && self.ctx.visible_area(Kind::Timer) == Some(Area::Peek))
    }

    fn start(&mut self, _ctx: &FeatureCtx) {
        self.refresh();
    }

    fn stop(&mut self, _ctx: &FeatureCtx) {
        self.reset();
    }

    fn demo(&mut self, ctx: &FeatureCtx, scenario: &str) {
        if !scenario.starts_with("timer") {
            return;
        }
        self.skew = Duration::ZERO; // a second pass (tour) starts from the real clock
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
}
