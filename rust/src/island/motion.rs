//! Spring animation and hover dwell (C# `Spring`, `HoverDwell`).

use std::f64::consts::PI;
use std::time::{Duration, Instant};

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

#[cfg(test)]
mod tests {
    use super::*;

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


}
