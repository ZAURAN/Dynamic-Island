//! Island sizes in DIP (C# `IslandLayout`).

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IslandSize {
    pub w: f64,
    pub h: f64,
    pub r: f64,
}

const fn size(w: f64, h: f64, r: f64) -> IslandSize {
    IslandSize { w, h, r }
}

pub const IDLE_PILL: IslandSize = size(180.0, 30.0, 15.0);
pub const IDLE_SLIVER: IslandSize = size(120.0, 5.0, 2.5);
pub const PEEK: IslandSize = size(400.0, 76.0, 28.0);
pub const BUBBLE: IslandSize = size(36.0, 36.0, 18.0);
/// Collapsed to zero height on the island's own line, so hiding is a smooth shrink.
pub const HIDDEN: IslandSize = size(120.0, 0.0, 0.0);
pub const TOP_GAP: f64 = 8.0;
pub const BUBBLE_GAP: f64 = 6.0;
pub const HOVER_MARGIN: f64 = 24.0;
pub const WINDOW_W: f64 = 760.0;
/// Taller than the largest island by the gap: the shape floats `TOP_GAP` below the window top, shadow and glow fit.
pub const WINDOW_H: f64 = 460.0 + TOP_GAP;

pub fn compact(content_w: f64) -> IslandSize {
    size(content_w.clamp(140.0, 420.0), 36.0, 18.0)
}

pub fn expanded(page_h: f64) -> IslandSize {
    size(560.0, page_h.clamp(200.0, 400.0), 36.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_clamped() {
        assert_eq!(compact(120.0).w, 140.0);
        assert_eq!(compact(999.0).w, 420.0);
        assert_eq!(expanded(10.0).h, 200.0);
        assert_eq!(expanded(999.0).h, 400.0);
    }

    #[test]
    fn radii_are_half_heights_for_the_capsules() {
        assert_eq!(IDLE_PILL, IslandSize { w: 180.0, h: 30.0, r: 15.0 });
        assert_eq!(IDLE_SLIVER, IslandSize { w: 120.0, h: 5.0, r: 2.5 });
        assert_eq!(PEEK, IslandSize { w: 400.0, h: 76.0, r: 28.0 });
        assert_eq!(compact(300.0), IslandSize { w: 300.0, h: 36.0, r: 18.0 });
        assert_eq!(expanded(300.0), IslandSize { w: 560.0, h: 300.0, r: 36.0 });
        assert_eq!(BUBBLE.r, 18.0);
        assert_eq!(TOP_GAP, 8.0);
        assert_eq!((WINDOW_W, WINDOW_H), (760.0, 468.0));
    }
}
