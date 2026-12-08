//! Pure island logic, ported from the C# `Core/Island` and `IslandShapeGeometry`: no Win32, no drawing, time injected.

use std::f64::consts::PI;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IslandSize {
    pub w: f64,
    pub h: f64,
    pub r: f64,
}

const fn size(w: f64, h: f64, r: f64) -> IslandSize {
    IslandSize { w, h, r }
}

pub const IDLE_PILL: IslandSize = size(180.0, 30.0, 13.0);
pub const IDLE_SLIVER: IslandSize = size(120.0, 5.0, 2.5);
pub const PEEK: IslandSize = size(400.0, 76.0, 28.0);
pub const HIDDEN: IslandSize = size(120.0, 0.0, 0.0);
pub const SHOULDER_RADIUS: f64 = 8.0;
pub const HOVER_MARGIN: f64 = 24.0;
pub const WINDOW_W: f64 = 760.0;
pub const WINDOW_H: f64 = 460.0;

pub fn compact(content_w: f64) -> IslandSize {
    size(content_w.clamp(300.0, 420.0), 36.0, 16.0)
}

pub fn expanded(page_h: f64) -> IslandSize {
    size(560.0, page_h.clamp(200.0, 400.0), 36.0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IslandMode {
    Hidden,
    Idle,
    Compact,
    Peek,
    Expanded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivityKind {
    Media,
    Agents,
    Timer,
    Shelf,
    Chat,
    Volume,
    Battery,
    Keyboard,
    Privacy,
    Onboarding,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdleStyle {
    Pill,
    Sliver,
    Hidden,
}

#[derive(Clone, Copy, Debug)]
pub struct PresenterInput {
    pub primary: Option<ActivityKind>,
    pub secondary: Option<ActivityKind>,
    pub peek: Option<ActivityKind>,
    pub hovering: bool,
    pub pinned: bool,
    pub force_expanded: bool,
    pub requested_page: Option<ActivityKind>,
    pub hidden_by_fullscreen: bool,
    pub hidden_by_user: bool,
    pub idle_style: IdleStyle,
    pub compact_content_w: f64,
    pub expanded_page_h: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IslandVisual {
    pub mode: IslandMode,
    pub content: Option<ActivityKind>,
    pub size: IslandSize,
    pub bubble: Option<ActivityKind>,
}

/// The single place deciding what the island shows.
pub fn present(i: &PresenterInput) -> IslandVisual {
    let v = |mode, content, size, bubble| IslandVisual { mode, content, size, bubble };
    if i.hidden_by_fullscreen || i.hidden_by_user {
        return v(IslandMode::Hidden, None, HIDDEN, None);
    }
    if i.hovering || i.pinned || i.force_expanded {
        let page = i.requested_page.or(i.primary).unwrap_or(ActivityKind::Media);
        return v(IslandMode::Expanded, Some(page), expanded(i.expanded_page_h), None);
    }
    if let Some(kind) = i.peek {
        return v(IslandMode::Peek, Some(kind), PEEK, None);
    }
    if let Some(kind) = i.primary {
        return v(IslandMode::Compact, Some(kind), compact(i.compact_content_w), i.secondary);
    }
    match i.idle_style {
        IdleStyle::Sliver => v(IslandMode::Idle, None, IDLE_SLIVER, None),
        IdleStyle::Hidden => v(IslandMode::Hidden, None, HIDDEN, None),
        IdleStyle::Pill => v(IslandMode::Idle, None, IDLE_PILL, None),
    }
}

/// Damped spring in SwiftUI terms: `response` is the undamped period (s), `damping` is ζ. Retargeting keeps velocity.
#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub value: f64,
    pub velocity: f64,
    pub target: f64,
    stiffness: f64,
    damping: f64,
}

impl Spring {
    const MAX_SUBSTEP: f64 = 1.0 / 120.0;
    const REST: f64 = 0.01;

    pub fn new(value: f64, response: f64, damping: f64) -> Self {
        let omega = 2.0 * PI / response.max(0.01);
        Self { value, velocity: 0.0, target: value, stiffness: omega * omega, damping: 2.0 * damping.max(0.0) * omega }
    }

    fn at_rest(&self) -> bool {
        (self.value - self.target).abs() < Self::REST && self.velocity.abs() < Self::REST
    }

    /// Semi-implicit Euler in substeps of at most 1/120 s. True while still moving.
    pub fn step(&mut self, dt: f64) -> bool {
        if self.at_rest() {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }
        if dt <= 0.0 {
            return true;
        }
        let n = (dt / Self::MAX_SUBSTEP).ceil();
        let h = dt / n;
        for _ in 0..n as u32 {
            let a = -self.stiffness * (self.value - self.target) - self.damping * self.velocity;
            self.velocity += a * h;
            self.value += self.velocity * h;
        }
        if !self.at_rest() {
            return true;
        }
        self.value = self.target;
        self.velocity = 0.0;
        false
    }

    pub fn snap(&mut self, value: f64) {
        self.value = value;
        self.target = value;
        self.velocity = 0.0;
    }
}

/// Over the island for 120 ms: hovering. Outside shape + margin for 350 ms: not hovering.
#[derive(Default)]
pub struct HoverDwell {
    pub hovering: bool,
    inside_since: Option<Instant>,
    outside_since: Option<Instant>,
    require_exit: bool,
}

impl HoverDwell {
    const ENTER: Duration = Duration::from_millis(120);
    const LEAVE: Duration = Duration::from_millis(350);

    /// Immediate hover (click on the island).
    pub fn enter(&mut self) {
        self.hovering = true;
        self.require_exit = false;
        self.outside_since = None;
    }

    /// True if `hovering` changed.
    pub fn update(&mut self, inside: bool, near: bool, now: Instant) -> bool {
        if self.require_exit {
            if near {
                return false;
            }
            self.require_exit = false;
        }
        if !self.hovering {
            if !inside {
                self.inside_since = None;
                return false;
            }
            if now - *self.inside_since.get_or_insert(now) < Self::ENTER {
                return false;
            }
            self.hovering = true;
            self.outside_since = None;
            return true;
        }
        if near {
            self.outside_since = None;
            return false;
        }
        if now - *self.outside_since.get_or_insert(now) < Self::LEAVE {
            return false;
        }
        self.hovering = false;
        self.inside_since = None;
        true
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PeekRequest {
    pub kind: ActivityKind,
    pub key: String,
    pub duration: Duration,
    pub sticky: bool,
    pub priority: i32,
}

/// One peek at a time in priority order, at least 0.8 s between changes; a higher priority replaces a lower one.
#[derive(Default)]
pub struct PeekQueue {
    pub current: Option<PeekRequest>,
    queue: Vec<PeekRequest>,
    shown_at: Option<Instant>,
    last_change: Option<Instant>,
}

impl PeekQueue {
    const MIN_GAP: Duration = Duration::from_millis(800);

    fn insert(&mut self, r: PeekRequest) {
        let i = self.queue.iter().position(|q| q.priority < r.priority).unwrap_or(self.queue.len());
        self.queue.insert(i, r);
    }

    pub fn enqueue(&mut self, r: PeekRequest, now: Instant) {
        if self.current.as_ref().is_some_and(|c| c.key == r.key) {
            self.current = Some(r);
            self.shown_at = Some(now);
        } else if let Some(i) = self.queue.iter().position(|q| q.key == r.key) {
            self.queue[i] = r;
        } else {
            self.insert(r);
        }
    }

    pub fn dismiss(&mut self, key: &str, now: Instant) {
        self.queue.retain(|q| q.key != key);
        if self.current.as_ref().is_some_and(|c| c.key == key) {
            self.current = None;
            self.last_change = Some(now);
        }
    }

    /// True if `current` changed.
    pub fn tick(&mut self, now: Instant) -> bool {
        let mut changed = false;
        if let (Some(c), Some(at)) = (&self.current, self.shown_at) {
            if !c.sticky && now - at >= c.duration {
                self.current = None;
                self.last_change = Some(now);
                changed = true;
            }
        }
        if self.queue.is_empty() || self.last_change.is_some_and(|t| now - t < Self::MIN_GAP) {
            return changed;
        }
        if let Some(c) = &self.current {
            if self.queue[0].priority <= c.priority {
                return changed;
            }
            if c.sticky {
                let back = c.clone();
                self.insert(back);
            }
        }
        self.current = Some(self.queue.remove(0));
        self.shown_at = Some(now);
        self.last_change = Some(now);
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seg {
    Line((f64, f64)),
    Arc { to: (f64, f64), rx: f64, ry: f64, clockwise: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Outline {
    pub start: (f64, f64),
    pub segs: Vec<Seg>,
}

fn radius(s: IslandSize) -> f64 {
    s.r.clamp(0.0, (s.w / 2.0).min(s.h).max(0.0))
}

fn shoulder_for(s: IslandSize, shoulder: f64) -> f64 {
    shoulder.min(s.h - radius(s)).clamp(0.0, shoulder)
}

/// Horizontal flare: full while the straight side is at least 2.5 DIP tall, fades out only as the shape collapses.
fn shoulder_x(s: IslandSize, shoulder: f64) -> f64 {
    shoulder * (shoulder_for(s, shoulder) / shoulder.min(2.5)).clamp(0.0, 1.0)
}

/// MacBook-notch outline: flat top on y = 0, concave shoulders, rounded bottom. Tolerates spring overshoot.
pub fn outline(size: IslandSize, center_x: f64, shoulder: f64) -> Option<Outline> {
    let s0 = IslandSize { w: size.w.max(0.0), h: size.h.max(0.0), r: size.r };
    if s0.w <= 0.01 || s0.h <= 0.01 {
        return None;
    }
    let (r, s, sx) = (radius(s0), shoulder_for(s0, shoulder), shoulder_x(s0, shoulder));
    let (left, right, h) = (center_x - s0.w / 2.0, center_x + s0.w / 2.0, s0.h);
    let mut segs = Vec::with_capacity(7);
    if s > 0.0 && sx > 0.0 {
        segs.push(Seg::Arc { to: (left, s), rx: sx, ry: s, clockwise: true });
    }
    segs.push(Seg::Line((left, h - r)));
    if r > 0.0 {
        segs.push(Seg::Arc { to: (left + r, h), rx: r, ry: r, clockwise: false });
    }
    segs.push(Seg::Line((right - r, h)));
    if r > 0.0 {
        segs.push(Seg::Arc { to: (right, h - r), rx: r, ry: r, clockwise: false });
    }
    segs.push(Seg::Line((right, s)));
    if s > 0.0 && sx > 0.0 {
        segs.push(Seg::Arc { to: (right + sx, 0.0), rx: sx, ry: s, clockwise: true });
    }
    Some(Outline { start: (left - sx, 0.0), segs })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> PresenterInput {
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
            expanded_page_h: 300.0,
        }
    }

    #[test]
    fn presenter_priority_order() {
        let mut i = input();
        assert_eq!(present(&i).size, IDLE_PILL);
        i.primary = Some(ActivityKind::Media);
        i.secondary = Some(ActivityKind::Agents);
        let c = present(&i);
        assert_eq!((c.mode, c.bubble), (IslandMode::Compact, Some(ActivityKind::Agents)));
        i.peek = Some(ActivityKind::Volume);
        assert_eq!(present(&i).mode, IslandMode::Peek);
        i.hovering = true;
        let e = present(&i);
        assert_eq!((e.mode, e.content, e.bubble), (IslandMode::Expanded, Some(ActivityKind::Media), None));
        i.hidden_by_fullscreen = true;
        assert_eq!(present(&i).mode, IslandMode::Hidden);
    }

    #[test]
    fn sizes_are_clamped() {
        assert_eq!(compact(10.0).w, 300.0);
        assert_eq!(compact(999.0).w, 420.0);
        assert_eq!(expanded(10.0).h, 200.0);
        assert_eq!(expanded(999.0).h, 400.0);
    }

    #[test]
    fn spring_settles_on_target_and_overshoots_once_underdamped() {
        let mut s = Spring::new(0.0, 0.42, 0.78);
        s.target = 100.0;
        let (mut peak, mut frames) = (0.0f64, 0);
        while s.step(1.0 / 60.0) {
            peak = peak.max(s.value);
            frames += 1;
            assert!(frames < 600, "spring never settled");
        }
        assert_eq!(s.value, 100.0);
        assert!(peak > 100.0 && peak < 110.0, "peak {peak}");
    }

    #[test]
    fn spring_at_rest_reports_no_motion() {
        let mut s = Spring::new(5.0, 0.42, 0.78);
        assert!(!s.step(1.0 / 60.0));
    }

    #[test]
    fn hover_needs_dwell_to_enter_and_leave() {
        let t = Instant::now();
        let ms = |n| t + Duration::from_millis(n);
        let mut h = HoverDwell::default();
        assert!(!h.update(true, true, ms(0)));
        assert!(!h.update(true, true, ms(100)));
        assert!(h.update(true, true, ms(120)));
        assert!(h.hovering);
        assert!(!h.update(false, true, ms(1000)));
        assert!(!h.update(false, false, ms(1100)));
        assert!(!h.update(false, false, ms(1400)));
        assert!(h.update(false, false, ms(1450)));
        assert!(!h.hovering);
    }

    fn peek(key: &str, priority: i32, sticky: bool) -> PeekRequest {
        PeekRequest { kind: ActivityKind::Media, key: key.into(), duration: Duration::from_secs(2), sticky, priority }
    }

    #[test]
    fn peek_higher_priority_preempts_and_sticky_returns() {
        let t = Instant::now();
        let s = |n: f64| t + Duration::from_secs_f64(n);
        let mut q = PeekQueue::default();
        q.enqueue(peek("low", 10, true), s(0.0));
        assert!(q.tick(s(0.0)));
        q.enqueue(peek("high", 50, false), s(0.1));
        assert!(!q.tick(s(0.5)), "0.8 s gap between changes");
        assert!(q.tick(s(0.9)));
        assert_eq!(q.current.as_ref().unwrap().key, "high");
        assert!(q.tick(s(2.9)), "transient high ends");
        assert!(q.current.is_none());
        assert!(q.tick(s(3.8)), "preempted sticky comes back");
        assert_eq!(q.current.as_ref().unwrap().key, "low");
    }

    #[test]
    fn outline_is_closed_notch() {
        let o = outline(IDLE_PILL, 380.0, SHOULDER_RADIUS).unwrap();
        assert_eq!(o.start, (380.0 - 90.0 - 8.0, 0.0));
        assert_eq!(o.segs.last(), Some(&Seg::Arc { to: (380.0 + 90.0 + 8.0, 0.0), rx: 8.0, ry: 8.0, clockwise: true }));
        assert_eq!(o.segs.len(), 7);
    }

    #[test]
    fn outline_tolerates_collapse_and_overshoot() {
        assert!(outline(HIDDEN, 380.0, SHOULDER_RADIUS).is_none());
        assert!(outline(size(-4.0, 30.0, 13.0), 380.0, SHOULDER_RADIUS).is_none());
        let sliver = outline(IDLE_SLIVER, 380.0, SHOULDER_RADIUS).unwrap();
        assert_eq!(sliver.start.0, 380.0 - 60.0 - 8.0, "5 DIP sliver keeps full shoulders");
    }
}
