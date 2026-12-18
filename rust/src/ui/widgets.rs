//! Shared colors and small drawings on top of `Draw`: pill buttons, progress bars, the check mark.

use super::render::{Draw, Font, Rect, Rgba};

pub const WHITE: Rgba = (1.0, 1.0, 1.0, 1.0);
pub const BLACK: Rgba = (0.0, 0.0, 0.0, 1.0);
pub const SECONDARY: Rgba = (0.92, 0.92, 0.96, 0.6);
pub const TERTIARY: Rgba = (0.92, 0.92, 0.96, 0.3);
pub const BUTTON_FILL: Rgba = (0.46, 0.46, 0.5, 0.24);
pub const BUTTON_FILL_ON: Rgba = (0.46, 0.46, 0.5, 0.36);
pub const ORANGE: Rgba = (1.0, 0.624, 0.039, 1.0);
pub const GREEN: Rgba = (0.188, 0.82, 0.345, 1.0);
pub const RED: Rgba = (1.0, 0.271, 0.227, 1.0);
pub const SEPARATOR: Rgba = (0.329, 0.329, 0.345, 0.65);
pub const GRAY_TINT: Rgba = (0.463, 0.463, 0.502, 1.0);

/// Width of a pill button with `label` in `Font::Body` (14 DIP padding each side).
pub fn pill_width(d: &Draw, label: &str) -> f64 {
    d.text_width(label, Font::Body) + 28.0
}

/// A 28-DIP pill button; `primary` = orange with black text.
pub fn pill(d: &Draw, r: Rect, label: &str, primary: bool) {
    let (fill, fg) = if primary { (ORANGE, BLACK) } else { (BUTTON_FILL, WHITE) };
    d.round(r, r.h / 2.0, fill);
    d.text(label, Font::Body, Rect { x: r.x + 14.0, w: r.w - 28.0, ..r }, fg);
}

/// A thin track with a filled part (`value` 0..1).
pub fn progress(d: &Draw, track: Rect, value: f64, fill: Rgba) {
    d.round(track, track.h / 2.0, BUTTON_FILL_ON);
    d.round(Rect { w: track.w * value.clamp(0.0, 1.0), ..track }, track.h / 2.0, fill);
}

/// A green check mark in a `size`-DIP box at `(x, y)`.
pub fn check(d: &Draw, x: f64, y: f64, size: f64) {
    let p = |a: f64, b: f64| (x + a * size / 24.0, y + b * size / 24.0);
    let w = 2.6 * size / 24.0;
    d.line(p(6.5, 12.5), p(10.2, 16.2), w, GREEN);
    d.line(p(10.2, 16.2), p(17.5, 8.5), w, GREEN);
}

/// A neutral disc of `size` at `x`, vertically centered on `cy`: the icon on it carries the color, the disc never does.
pub fn circle(d: &Draw, x: f64, cy: f64, size: f64) {
    d.round(Rect { x, y: cy - size / 2.0, w: size, h: size }, size / 2.0, (1.0, 1.0, 1.0, 0.1));
}

/// Title over subtitle, the way peeks show them, centered on `cy`.
pub fn peek_texts(d: &Draw, x: f64, right: f64, cy: f64, title: &str, subtitle: &str, sub: Rgba) {
    let w = right - 18.0 - x;
    d.text(title, Font::PeekTitle, Rect { x, y: cy - 21.0, w, h: 22.0 }, WHITE);
    d.text(subtitle, Font::PeekSub, Rect { x, y: cy + 1.0, w, h: 20.0 }, sub);
}

/// A vertical scroll position for a list or text taller than its view. Keep one in the feature; feed it the wheel,
/// draw the content with `d.clip(view, |d| d.offset(0.0, -scroll.offset, |d| …))`, then `scroll.bar(d, view)`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Scroll {
    pub offset: f64,
    /// Height of everything inside (`Draw::measure_wrap`, rows × row height).
    pub content: f64,
    /// Height of the visible part.
    pub view: f64,
}

impl Scroll {
    /// DIP per wheel notch (120).
    pub const STEP: f64 = 48.0;

    pub fn max(&self) -> f64 {
        (self.content - self.view).max(0.0)
    }

    /// New sizes; the offset stays inside (content shrank → it moves up).
    pub fn set_sizes(&mut self, content: f64, view: f64) {
        (self.content, self.view) = (content, view);
        self.offset = self.offset.clamp(0.0, self.max());
    }

    /// `PointerKind::Wheel(delta)`; true if the offset moved (redraw).
    pub fn wheel(&mut self, delta: f64) -> bool {
        let before = self.offset;
        self.offset = (self.offset - delta / 120.0 * Self::STEP).clamp(0.0, self.max());
        self.offset != before
    }

    /// Shows the bottom (a growing chat answer).
    pub fn to_end(&mut self) {
        self.offset = self.max();
    }

    /// A thin bar at the right edge of `view` while the content overflows.
    pub fn bar(&self, d: &Draw, view: Rect) {
        if self.max() <= 0.0 || self.content <= 0.0 {
            return;
        }
        let h = (view.h * view.h / self.content).max(16.0).min(view.h);
        let y = view.y + (view.h - h) * self.offset / self.max();
        d.round(Rect { x: view.right() - 3.0, y, w: 3.0, h }, 1.5, TERTIARY);
    }
}

#[cfg(test)]
mod tests {
    use super::Scroll;

    #[test]
    fn scroll_moves_by_wheel_notches_and_stays_inside_the_content() {
        let mut s = Scroll::default();
        s.set_sizes(300.0, 100.0);
        assert!(s.wheel(-120.0), "wheel towards the user scrolls down");
        assert_eq!(s.offset, Scroll::STEP);
        s.wheel(-1200.0);
        assert_eq!(s.offset, 200.0, "never past the end");
        assert!(!s.wheel(-120.0));
        s.set_sizes(150.0, 100.0);
        assert_eq!(s.offset, 50.0, "content shrank: the offset follows");
        s.wheel(1200.0);
        assert_eq!(s.offset, 0.0);
        s.set_sizes(80.0, 100.0);
        assert!(!s.wheel(-120.0), "fits: nothing to scroll");
    }
}
