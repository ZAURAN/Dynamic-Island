//! Spring animation and hover dwell (C# `Spring`, `HoverDwell`).

use std::f64::consts::PI;
use std::time::{Duration, Instant};

/// A spring's feel in SwiftUI terms: `response` is the undamped period (s), `damping` is ζ.
/// The presets stay at or under 3 % overshoot: the island arrives softly, it never wobbles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Feel {
    pub response: f64,
    pub damping: f64,
}

impl Feel {
    /// Quick and firm: collapsing, hiding, the bubble merging back.
    pub const fn snappy() -> Self {
        Self { response: 0.32, damping: 0.86 }
    }

    /// The everyday morph: idle ↔ compact ↔ peek, the gap, content changes.
    pub const fn smooth() -> Self {
        Self { response: 0.42, damping: 0.8 }
    }

    /// The expanding panel and the bubble's droplet: soft, a touch of jelly on arrival.
    pub const fn gentle() -> Self {
        Self { response: 0.5, damping: 0.76 }
    }

    /// Windows «animation effects» off: critically damped and shorter — nothing overshoots.
    pub fn reduced(self) -> Self {
        Self { response: self.response * 0.6, damping: 1.0 }
    }

    /// `self`, or its reduced form.
    pub fn pick(self, reduced: bool) -> Self {
        if reduced {
            self.reduced()
        } else {
            self
        }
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
        let mut s = Self { value, velocity: 0.0, target: value, stiffness: 0.0, damping: 0.0 };
        s.retune(response, damping);
        s
    }

    pub fn with(value: f64, feel: Feel) -> Self {
        Self::new(value, feel.response, feel.damping)
    }

    /// Changes the feel to a preset; keeps value and velocity.
    pub fn tune(&mut self, feel: Feel) {
        self.retune(feel.response, feel.damping);
    }

    /// Changes the feel; keeps value and velocity.
    pub fn retune(&mut self, response: f64, damping: f64) {
        let omega = 2.0 * PI / response.max(0.01);
        self.stiffness = omega * omega;
        self.damping = 2.0 * damping.max(0.0) * omega;
    }

    /// The current feel: `(response, damping ratio ζ)`.
    pub fn feel(&self) -> (f64, f64) {
        let omega = self.stiffness.sqrt();
        (2.0 * PI / omega, self.damping / (2.0 * omega))
    }

    /// Adds velocity: the value swings away from the target and settles back.
    pub fn kick(&mut self, velocity: f64) {
        self.velocity += velocity;
    }

    pub fn at_rest(&self) -> bool {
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

    /// Stops hovering; with `require_exit` the cursor must leave the zone before it can hover again.
    pub fn reset(&mut self, require_exit: bool) {
        self.hovering = false;
        self.inside_since = None;
        self.outside_since = None;
        self.require_exit = require_exit;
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

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f64 = 1.0 / 60.0;

    fn run(s: &mut Spring, seconds: f64, mut on_frame: impl FnMut(f64)) {
        for _ in 0..(seconds / FRAME).round() as u32 {
            s.step(FRAME);
            on_frame(s.value);
        }
    }

    fn spring(value: f64, response: f64, damping: f64, target: f64) -> Spring {
        let mut s = Spring::new(value, response, damping);
        s.target = target;
        s
    }

    #[test]
    fn spring_converges_to_target_and_comes_to_rest() {
        let mut s = spring(0.0, 0.42, 0.78, 100.0);
        assert!(!s.at_rest());
        run(&mut s, 3.0, |_| {});
        assert!(s.at_rest());
        assert!((s.value - 100.0).abs() < 0.01);
        assert!(!s.step(FRAME), "at rest → reports not moving");
    }

    #[test]
    fn underdamped_spring_overshoots_like_theory() {
        // ζ = 0.78 → peak overshoot exp(-ζπ/√(1-ζ²)) ≈ 2 %
        let mut s = spring(0.0, 0.42, 0.78, 100.0);
        let mut max = 0.0f64;
        run(&mut s, 2.0, |v| max = max.max(v));
        assert!((101.0..=103.5).contains(&max), "peak {max}");
    }

    #[test]
    fn response_is_the_undamped_period() {
        let mut s = spring(1.0, 0.5, 0.0001, 0.0);
        let mut min = 1.0f64;
        run(&mut s, 0.25, |v| min = min.min(v));
        assert!(min < -0.95, "min {min}");
        run(&mut s, 0.25, |_| {});
        assert!((0.9..=1.05).contains(&s.value), "{}", s.value);
    }

    #[test]
    fn retarget_mid_flight_keeps_velocity_and_position() {
        let mut s = spring(0.0, 0.42, 0.78, 100.0);
        run(&mut s, 0.1, |_| {});
        let (v, x) = (s.velocity, s.value);
        assert!(v > 0.0);
        s.target = -50.0;
        s.step(FRAME);
        assert!((0.0..=v * FRAME * 1.01).contains(&(s.value - x)), "keeps moving forward first — no jump");
    }

    #[test]
    fn retune_keeps_value_and_velocity_and_changes_the_feel() {
        let mut s = spring(0.0, 0.42, 0.78, 10.0);
        run(&mut s, 0.05, |_| {});
        let (v, x) = (s.velocity, s.value);
        s.retune(0.34, 0.86);
        assert_eq!((s.velocity, s.value), (v, x));
        let mut slow = spring(0.0, 0.42, 0.78, 1.0);
        slow.retune(2.0, 1.0);
        slow.step(0.1);
        let mut fast = spring(0.0, 0.42, 0.78, 1.0);
        fast.step(0.1);
        assert!(slow.value < fast.value / 2.0, "a 2 s response is much slower: {} vs {}", slow.value, fast.value);
    }

    #[test]
    fn large_frame_is_substepped_and_stays_stable() {
        let mut s = spring(0.0, 0.1, 0.5, 1.0);
        s.step(2.0);
        assert!((0.99..=1.01).contains(&s.value), "{}", s.value);
    }

    #[test]
    fn snap_sets_value_and_target_and_stops() {
        let mut s = spring(0.0, 0.42, 0.78, 100.0);
        run(&mut s, 0.1, |_| {});
        s.snap(42.0);
        assert_eq!((s.value, s.target, s.velocity), (42.0, 42.0, 0.0));
        assert!(s.at_rest());
    }

    #[test]
    fn kick_swings_and_settles_back() {
        // the alert «вздрагивание»: spring 1 / 0.32 / 0.35 kicked by 1.17 swells to ≈ 1.04 and calms down
        let mut s = Spring::new(1.0, 0.32, 0.35);
        s.kick(1.17);
        let mut max = 1.0f64;
        run(&mut s, 3.0, |v| max = max.max(v));
        assert!(max > 1.03 && max <= 1.041, "swelled to {max}");
        assert!(s.at_rest() && s.value == 1.0);
    }

    /// Steps 0 → 1 at 240 Hz for 2 s: (peak, settling time to within 1 % for good).
    fn measure(feel: Feel) -> (f64, f64) {
        let mut s = Spring::with(0.0, feel);
        s.target = 1.0;
        let (dt, mut peak, mut settled) = (1.0 / 240.0, 0.0f64, 0.0);
        for i in 1..=480 {
            s.step(dt);
            peak = peak.max(s.value);
            if (s.value - 1.0).abs() > 0.01 {
                settled = i as f64 * dt;
            }
        }
        (peak, settled)
    }

    #[test]
    fn presets_overshoot_at_most_3_percent_and_settle_in_order() {
        let mut last = 0.0;
        for (name, feel, max_settle) in [("snappy", Feel::snappy(), 0.35), ("smooth", Feel::smooth(), 0.5), ("gentle", Feel::gentle(), 0.65)] {
            let (peak, settle) = measure(feel);
            // ζ → overshoot exp(−ζπ/√(1−ζ²)): 0.75 → 2.8 %, 0.72 → 3.9 %
            assert!(peak > 1.0 && peak <= 1.03, "{name}: peak {peak:.4}");
            assert!(settle <= max_settle, "{name}: settles in {settle:.3} s");
            assert!(settle > last, "{name} is slower than the one before: {settle:.3} vs {last:.3}");
            last = settle;
        }
    }

    #[test]
    fn reduced_motion_never_overshoots_and_is_no_slower() {
        for feel in [Feel::snappy(), Feel::smooth(), Feel::gentle()] {
            let (peak, settle) = measure(feel.reduced());
            assert!(peak <= 1.0 + 1e-9, "{feel:?}: peak {peak}");
            assert!(settle <= measure(feel).1 + 1e-9, "{feel:?}: {settle:.3} s");
            assert_eq!(feel.pick(true), feel.reduced());
            assert_eq!(feel.pick(false), feel);
        }
    }

    fn ms(n: u64) -> Instant {
        T0.with(|t| *t + Duration::from_millis(n))
    }

    thread_local! { static T0: Instant = Instant::now(); }

    #[test]
    fn hovers_after_120_ms_over_the_island() {
        let mut d = HoverDwell::default();
        assert!(!d.update(true, true, ms(0)));
        assert!(!d.update(true, true, ms(100)));
        assert!(d.update(true, true, ms(120)));
        assert!(d.hovering);
    }

    #[test]
    fn passing_through_quickly_does_not_hover() {
        let mut d = HoverDwell::default();
        d.update(true, true, ms(0));
        d.update(true, true, ms(80));
        d.update(false, true, ms(100));
        d.update(true, true, ms(150));
        assert!(!d.update(true, true, ms(250)), "dwell restarted at 150");
        assert!(d.update(true, true, ms(270)));
    }

    #[test]
    fn leaves_after_350_ms_beyond_the_margin_and_margin_keeps_it_open() {
        let mut d = HoverDwell::default();
        d.update(true, true, ms(0));
        d.update(true, true, ms(120));
        d.update(false, true, ms(200));
        assert!(!d.update(false, true, ms(2000)));
        assert!(d.hovering);
        d.update(false, false, ms(2100));
        assert!(!d.update(false, false, ms(2400)));
        assert!(d.update(false, false, ms(2450)));
        assert!(!d.hovering);
    }

    #[test]
    fn reset_with_require_exit_needs_the_cursor_to_leave_first() {
        let mut d = HoverDwell::default();
        d.enter();
        assert!(d.hovering);
        d.reset(true);
        assert!(!d.hovering);
        d.update(true, true, ms(0));
        assert!(!d.update(true, true, ms(500)));
        d.update(false, false, ms(600));
        d.update(true, true, ms(700));
        assert!(d.update(true, true, ms(820)));
    }
}
