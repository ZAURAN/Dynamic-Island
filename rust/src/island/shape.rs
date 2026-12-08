//! The island outline (current notch form; task 02 turns it into the floating capsule).

use super::layout::IslandSize;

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
    use crate::island::layout::{HIDDEN, IDLE_PILL, IDLE_SLIVER, SHOULDER_RADIUS};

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
        assert!(outline(IslandSize { w: -4.0, h: 30.0, r: 13.0 }, 380.0, SHOULDER_RADIUS).is_none());
        let sliver = outline(IDLE_SLIVER, 380.0, SHOULDER_RADIUS).unwrap();
        assert_eq!(sliver.start.0, 380.0 - 60.0 - 8.0, "5 DIP sliver keeps full shoulders");
    }
}
