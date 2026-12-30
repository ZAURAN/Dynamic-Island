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
/// «Монобровь»: how far its top corners flare out along the screen edge.
pub const NOTCH_FLARE: f64 = 6.0;
pub const BUBBLE_GAP: f64 = 6.0;
pub const HOVER_MARGIN: f64 = 24.0;
pub const WINDOW_W: f64 = 760.0;
/// Taller than the largest island by the gap: the shape floats `TOP_GAP` below the window top, shadow and glow fit.
pub const WINDOW_H: f64 = 460.0 + TOP_GAP;

/// «Размер острова» (`islandScale`): Маленький 0.85, Обычный 1.0, Крупный 1.2; anything else is clamped to this range.
pub const SCALE_MIN: f64 = 0.75;
pub const SCALE_MAX: f64 = 1.4;

pub fn clamp_scale(k: f64) -> f64 {
    if k.is_finite() {
        k.clamp(SCALE_MIN, SCALE_MAX)
    } else {
        1.0
    }
}

// Every size here is in island units. On screen a unit is `k` DIP: the window renders at `k` × the monitor's DPI, so
// the shape, fonts and paddings grow together — only the gap above the island stays `TOP_GAP` DIP.

/// `s` as it shows on screen, in DIP.
pub fn on_screen(s: IslandSize, k: f64) -> IslandSize {
    size(s.w * k, s.h * k, s.r * k)
}

/// The gap in island units that shows as `TOP_GAP` DIP.
pub fn gap(k: f64) -> f64 {
    TOP_GAP / k
}

/// Bottom corner radius of the «монобровь»: tighter than the capsule's, so it reads as a cut-out, not a tab.
pub fn notch_radius(s: IslandSize) -> f64 {
    s.r.min(s.h / 3.0)
}

/// The island window in DIP.
pub fn window(k: f64) -> (f64, f64) {
    (WINDOW_W * k, WINDOW_H * k)
}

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

    fn near(a: IslandSize, b: IslandSize) -> bool {
        (a.w - b.w).abs() < 1e-9 && (a.h - b.h).abs() < 1e-9 && (a.r - b.r).abs() < 1e-9
    }

    #[test]
    fn small_and_large_scale_everything_but_the_gap() {
        // Маленький: 300 × 36 compact → 255 × 30.6, r 15.3; the full panel 560 × 400 → 476 × 340
        assert!(near(on_screen(compact(300.0), 0.85), size(255.0, 30.6, 15.3)));
        assert!(near(on_screen(expanded(999.0), 0.85), size(476.0, 340.0, 30.6)));
        // Крупный: → 360 × 43.2, r 21.6; 672 × 480, r 43.2
        assert!(near(on_screen(compact(300.0), 1.2), size(360.0, 43.2, 21.6)));
        assert!(near(on_screen(expanded(999.0), 1.2), size(672.0, 480.0, 43.2)));
        for k in [0.85, 1.0, 1.2] {
            assert!((gap(k) * k - 8.0).abs() < 1e-9, "the gap shows as 8 DIP at {k}");
            let (w, h) = window(k);
            let big = on_screen(expanded(999.0), k);
            assert!(big.w + 2.0 * 24.0 * k <= w && 8.0 + big.h + 32.0 * k <= h, "the panel and its shadow fit at {k}");
        }
        assert_eq!(window(1.2), (912.0, 561.6));
    }

    #[test]
    fn scale_is_clamped_to_the_setting_range() {
        assert_eq!(clamp_scale(0.5), 0.75);
        assert_eq!(clamp_scale(3.0), 1.4);
        assert_eq!(clamp_scale(f64::NAN), 1.0);
        assert_eq!(clamp_scale(0.85), 0.85);
    }
}
