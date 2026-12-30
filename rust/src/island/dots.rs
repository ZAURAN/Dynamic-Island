//! Where the mic / camera dots sit (C# `PrivacyDotsLayout`). The dots live in a strip reserved at the right edge of the
//! shape: the island is widened by the strip on both sides (stays symmetric), the content keeps its own width.

use super::layout::IslandSize;
use super::presenter::IslandVisual;
use super::IslandMode;

pub const DOT: f64 = 6.0;
pub const STEP: f64 = 10.0;
pub const PAD: f64 = 6.0;

/// A rectangle in window DIP (shape top = 0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Box {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Box {
    pub fn intersects(&self, o: &Box) -> bool {
        self.left < o.right && o.left < self.right && self.top < o.bottom && o.top < self.bottom
    }
}

fn count(mic: bool, cam: bool) -> usize {
    mic as usize + cam as usize
}

/// Strip width at one side; 0 when no dots or when the shape carries no content (idle, hidden).
pub fn reserve(mic: bool, cam: bool, mode: IslandMode) -> f64 {
    let n = count(mic, cam);
    if n > 0 && matches!(mode, IslandMode::Compact | IslandMode::Peek | IslandMode::Expanded) {
        n as f64 * STEP + PAD
    } else {
        0.0
    }
}

pub fn widen(v: IslandVisual, reserve: f64) -> IslandVisual {
    if reserve <= 0.0 {
        return v;
    }
    IslandVisual { size: IslandSize { w: v.size.w + 2.0 * reserve, ..v.size }, ..v }
}

/// The content layer: the shape without the strip on both sides.
pub fn content(size: IslandSize, center_x: f64, reserve: f64) -> Box {
    Box { left: center_x - size.w / 2.0 + reserve, top: 0.0, right: center_x + size.w / 2.0 - reserve, bottom: size.h }
}

/// The dots themselves (each `DOT` wide, `STEP` apart), vertically centered on the shape up to a peek's height:
/// mid-height of a compact or a peek (not up in a peek's rounded corner), level with the tabs of an open island.
pub fn dots(size: IslandSize, center_x: f64, mic: bool, cam: bool, reserve: f64) -> Box {
    let (w, right) = (count(mic, cam) as f64 * STEP, center_x + size.w / 2.0);
    let left = if reserve > 0.0 { right - reserve + PAD / 2.0 } else { right - 12.0 - w };
    let top = (size.h.min(super::layout::PEEK.h) - DOT) / 2.0;
    Box { left, top, right: left + w, bottom: top + DOT }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::island::presenter::{compute, PresenterInput};
    use crate::island::Kind;

    const CX: f64 = 380.0;

    fn show(mode: IslandMode, mic: bool, cam: bool, content_w: f64) -> IslandVisual {
        let i = PresenterInput {
            primary: Some(Kind::Agents),
            peek: (mode == IslandMode::Peek).then_some(Kind::Agents),
            hovering: mode == IslandMode::Expanded,
            requested_page: Some(Kind::Agents),
            compact_content_w: content_w,
            expanded_page_h: 240.0,
            ..Default::default()
        };
        let v = compute(&i);
        widen(v, reserve(mic, cam, v.mode))
    }

    #[test]
    fn dots_never_overlap_the_content_and_the_island_grows_instead_of_squeezing_it() {
        use IslandMode::*;
        for (mode, mic, cam, cw) in [(Compact, true, false, 420.0), (Compact, true, true, 300.0), (Compact, false, true, 360.0), (Peek, true, true, 300.0), (Expanded, true, false, 300.0), (Expanded, true, true, 300.0)] {
            let bare = show(mode, false, false, cw);
            let v = show(mode, mic, cam, cw);
            let r = reserve(mic, cam, v.mode);
            let c = content(v.size, CX, r);
            let d = dots(v.size, CX, mic, cam, r);
            assert!(!d.intersects(&c), "{mode:?}: dots {d:?} vs content {c:?}");
            assert_eq!(c.right - c.left, bare.size.w, "{mode:?}: content keeps its full width");
            assert!(v.size.w > bare.size.w, "{mode:?}: the island got wider");
            assert!(d.right <= CX + v.size.w / 2.0, "{mode:?}: dots inside the shape");
        }
    }

    #[test]
    fn no_dots_no_change_and_an_empty_idle_capsule_is_not_widened() {
        assert_eq!(reserve(false, false, IslandMode::Compact), 0.0);
        assert_eq!(reserve(true, true, IslandMode::Idle), 0.0);
        assert_eq!(reserve(true, true, IslandMode::Hidden), 0.0);
    }
}
