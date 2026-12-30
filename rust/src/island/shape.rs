//! The island outline (C# `IslandShapeGeometry`): a rounded rectangle, all four corners with one radius, in shape
//! coordinates (y = 0 is the top of the shape). Tolerates spring overshoot (negative or odd values are clamped).

use super::layout::IslandSize;

/// A filled capsule: `left`/`top` and size in DIP, corner radius `r` already clamped to `min(w, h) / 2`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Capsule {
    pub left: f64,
    pub top: f64,
    pub w: f64,
    pub h: f64,
    pub r: f64,
}

impl Capsule {
    pub fn right(&self) -> f64 {
        self.left + self.w
    }

    pub fn bottom(&self) -> f64 {
        self.top + self.h
    }

    /// Inside the filled shape (rounded corners excluded).
    pub fn contains(&self, x: f64, y: f64) -> bool {
        if x < self.left || x > self.right() || y < self.top || y > self.bottom() {
            return false;
        }
        // distance to the nearest corner circle center, only matters inside the corner squares
        let cx = x.clamp(self.left + self.r, self.right() - self.r);
        let cy = y.clamp(self.top + self.r, self.bottom() - self.r);
        (x - cx).powi(2) + (y - cy).powi(2) <= self.r * self.r
    }

    /// The «монобровь»: the rounded top slides up past the screen edge, so what stays visible has a flat top.
    pub fn hung(self) -> Capsule {
        Capsule { top: self.top - self.r, h: self.h + self.r, ..self }
    }
}

/// The shape for `size` centered on `center_x` with its top at y = 0; None when it has collapsed to nothing.
pub fn build(size: IslandSize, center_x: f64) -> Option<Capsule> {
    let (w, h) = (size.w.max(0.0), size.h.max(0.0));
    if w <= 0.01 || h <= 0.01 {
        return None;
    }
    let r = size.r.clamp(0.0, (w / 2.0).min(h / 2.0).max(0.0));
    Some(Capsule { left: center_x - w / 2.0, top: 0.0, w, h, r })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::island::layout::{expanded, HIDDEN, IDLE_PILL, IDLE_SLIVER};

    fn bounds(c: Capsule) -> (f64, f64, f64, f64) {
        (c.left, c.top, c.w, c.h)
    }

    #[test]
    fn pill_is_a_capsule_with_all_four_corners_rounded_and_no_shoulders() {
        let g = build(IDLE_PILL, 380.0).unwrap();
        assert_eq!(bounds(g), (380.0 - 90.0, 0.0, 180.0, 30.0), "exactly 180 × 30, nothing flares past the sides");
        assert!(!g.contains(380.0 - 90.0 + 0.5, 0.5), "rounded top-left");
        assert!(!g.contains(380.0 + 90.0 - 0.5, 0.5), "rounded top-right");
        assert!(!g.contains(380.0 - 90.0 + 0.5, 29.5), "rounded bottom-left");
        assert!(!g.contains(380.0 + 90.0 - 0.5, 29.5), "rounded bottom-right");
        assert!(g.contains(380.0, 15.0));
        assert!(g.contains(380.0, 0.5), "flat top between the arcs");
    }

    #[test]
    fn expanded_top_corners_are_rounded_with_radius_36() {
        let g = build(expanded(300.0), 380.0).unwrap();
        assert_eq!(bounds(g), (380.0 - 280.0, 0.0, 560.0, 300.0));
        assert!(!g.contains(380.0 - 280.0 + 5.0, 5.0), "inside the 36 DIP arc's cut-off");
        assert!(g.contains(380.0 - 280.0 + 36.0, 5.0));
    }

    #[test]
    fn hung_from_the_edge_the_top_is_flat_and_the_bottom_stays_rounded() {
        let g = build(IDLE_PILL, 380.0).unwrap().hung();
        assert_eq!(g.bottom(), 30.0, "the visible height is the same");
        assert!(g.contains(290.5, 0.5) && g.contains(469.5, 0.5), "square top corners");
        assert!(!g.contains(290.5, 29.5) && !g.contains(469.5, 29.5), "rounded bottom corners");
    }

    #[test]
    fn sliver_is_a_thin_capsule_and_hidden_is_empty() {
        assert_eq!(bounds(build(IDLE_SLIVER, 380.0).unwrap()), (380.0 - 60.0, 0.0, 120.0, 5.0));
        assert!(build(HIDDEN, 380.0).is_none());
    }

    #[test]
    fn overshooting_spring_values_never_break_the_shape() {
        assert!(build(IslandSize { w: -3.0, h: 40.0, r: 50.0 }, 380.0).is_none());
        let g = build(IslandSize { w: 300.0, h: 20.0, r: 40.0 }, 380.0).unwrap();
        assert_eq!(bounds(g), (380.0 - 150.0, 0.0, 300.0, 20.0));
        assert_eq!(g.r, 10.0, "radius larger than h/2 is clamped");
        assert!(g.contains(380.0 - 150.0 + 10.0, 0.5), "the clamped arc ends at x = left + h/2");
    }
}
