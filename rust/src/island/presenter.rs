//! The single place deciding what the island shows (C# `IslandPresenter.Compute`).

use super::layout::{compact, expanded, IslandSize, HIDDEN, IDLE_PILL, IDLE_SLIVER, PEEK};
use super::{IslandMode, Kind};
use crate::app::settings::IdleStyle;

#[derive(Clone, Copy, Debug)]
pub struct PresenterInput {
    pub primary: Option<Kind>,
    pub secondary: Option<Kind>,
    pub peek: Option<Kind>,
    pub hovering: bool,
    pub pinned: bool,
    pub force_expanded: bool,
    pub requested_page: Option<Kind>,
    pub hidden_by_fullscreen: bool,
    pub hidden_by_user: bool,
    pub idle_style: IdleStyle,
    pub compact_content_w: f64,
    pub expanded_page_h: f64,
    /// A window's top edge is under the island (a maximized browser's tabs): compact and pill shrink to the sliver.
    pub tucked: bool,
}

impl Default for PresenterInput {
    fn default() -> Self {
        Self {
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
            compact_content_w: 140.0,
            expanded_page_h: 200.0,
            tucked: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IslandVisual {
    pub mode: IslandMode,
    pub content: Option<Kind>,
    pub size: IslandSize,
    pub bubble: Option<Kind>,
}

impl Default for IslandVisual {
    fn default() -> Self {
        Self { mode: IslandMode::Idle, content: None, size: IDLE_PILL, bubble: None }
    }
}

/// hidden → Hidden; hover/pin/force → Expanded (page = requested ?? primary ?? Media); peek → Peek;
/// primary (not tucked) → Compact (+ bubble); else idle by style (tucked pill → sliver; Hidden style keeps the hover zone).
pub fn compute(i: &PresenterInput) -> IslandVisual {
    let v = |mode, content, size, bubble| IslandVisual { mode, content, size, bubble };
    if i.hidden_by_fullscreen || i.hidden_by_user {
        return v(IslandMode::Hidden, None, HIDDEN, None);
    }
    if i.hovering || i.pinned || i.force_expanded {
        let page = i.requested_page.or(i.primary).unwrap_or(Kind::Media);
        return v(IslandMode::Expanded, Some(page), expanded(i.expanded_page_h), None);
    }
    if let Some(kind) = i.peek {
        return v(IslandMode::Peek, Some(kind), PEEK, None);
    }
    if let Some(kind) = i.primary.filter(|_| !i.tucked) {
        return v(IslandMode::Compact, Some(kind), compact(i.compact_content_w), i.secondary);
    }
    // tucked: only a sliver stays over the window's tabs; peeks and hover still open the island
    match if i.tucked && i.idle_style == IdleStyle::Pill { IdleStyle::Sliver } else { i.idle_style } {
        IdleStyle::Sliver => v(IslandMode::Idle, None, IDLE_SLIVER, None),
        IdleStyle::Hidden => v(IslandMode::Hidden, None, HIDDEN, None),
        IdleStyle::Pill => v(IslandMode::Idle, None, IDLE_PILL, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::island::layout::{IDLE_SLIVER, PEEK};

    // C# IslandPresenterTests.In: compact 360, page 260 unless given
    fn input() -> PresenterInput {
        PresenterInput { compact_content_w: 360.0, expanded_page_h: 260.0, ..Default::default() }
    }

    fn with(f: impl FnOnce(&mut PresenterInput)) -> IslandVisual {
        let mut i = input();
        f(&mut i);
        compute(&i)
    }

    #[test]
    fn hidden_wins_over_everything() {
        let v = with(|i| (i.primary, i.peek, i.hovering, i.force_expanded, i.hidden_by_fullscreen) = (Some(Kind::Media), Some(Kind::Agents), true, true, true));
        assert_eq!(v.mode, IslandMode::Hidden);
        assert_eq!(with(|i| (i.primary, i.pinned, i.hidden_by_user) = (Some(Kind::Media), true, true)).mode, IslandMode::Hidden);
        assert_eq!(with(|i| i.hidden_by_fullscreen = true).size.h, 0.0);
    }

    #[test]
    fn tucked_shrinks_compact_and_pill_to_sliver_but_keeps_peek_and_hover() {
        assert_eq!(with(|i| (i.primary, i.tucked) = (Some(Kind::Media), true)).size, IDLE_SLIVER);
        assert_eq!(with(|i| i.tucked = true).size, IDLE_SLIVER);
        assert_eq!(with(|i| (i.idle_style, i.tucked) = (IdleStyle::Hidden, true)).mode, IslandMode::Hidden);
        assert_eq!(with(|i| (i.primary, i.peek, i.tucked) = (Some(Kind::Media), Some(Kind::Agents), true)).mode, IslandMode::Peek);
        assert_eq!(with(|i| (i.primary, i.hovering, i.tucked) = (Some(Kind::Media), true, true)).mode, IslandMode::Expanded);
    }

    #[test]
    fn hover_pin_or_force_expand_to_requested_then_primary_then_media() {
        let v = with(|i| (i.primary, i.peek, i.hovering, i.requested_page) = (Some(Kind::Agents), Some(Kind::Agents), true, Some(Kind::Chat)));
        assert_eq!((v.mode, v.content, v.bubble), (IslandMode::Expanded, Some(Kind::Chat), None));
        assert_eq!(with(|i| (i.primary, i.pinned) = (Some(Kind::Agents), true)).content, Some(Kind::Agents));
        assert_eq!(with(|i| i.force_expanded = true).content, Some(Kind::Media));
    }

    #[test]
    fn expanded_size_is_560_wide_height_clamped_200_to_400_radius_36() {
        assert_eq!(with(|i| i.hovering = true).size, IslandSize { w: 560.0, h: 260.0, r: 36.0 });
        assert_eq!(with(|i| (i.hovering, i.expanded_page_h) = (true, 120.0)).size.h, 200.0);
        assert_eq!(with(|i| (i.hovering, i.expanded_page_h) = (true, 900.0)).size.h, 400.0);
    }

    #[test]
    fn peek_beats_compact_and_uses_peek_size() {
        let v = with(|i| (i.primary, i.secondary, i.peek) = (Some(Kind::Media), Some(Kind::Timer), Some(Kind::Agents)));
        assert_eq!((v.mode, v.content, v.size), (IslandMode::Peek, Some(Kind::Agents), PEEK));
        assert_eq!(PEEK, IslandSize { w: 400.0, h: 76.0, r: 28.0 });
    }

    #[test]
    fn compact_shows_primary_with_secondary_bubble_and_clamps_width() {
        let v = with(|i| (i.primary, i.secondary, i.compact_content_w) = (Some(Kind::Media), Some(Kind::Agents), 350.0));
        assert_eq!((v.mode, v.content, v.bubble), (IslandMode::Compact, Some(Kind::Media), Some(Kind::Agents)));
        assert_eq!(v.size, IslandSize { w: 350.0, h: 36.0, r: 18.0 });
        assert_eq!(with(|i| (i.primary, i.compact_content_w) = (Some(Kind::Media), 120.0)).size.w, 140.0);
        assert_eq!(with(|i| (i.primary, i.compact_content_w) = (Some(Kind::Media), 999.0)).size.w, 420.0);
        assert_eq!(with(|i| i.primary = Some(Kind::Media)).bubble, None);
    }

    #[test]
    fn idle_follows_idle_style() {
        let pill = compute(&input());
        assert_eq!((pill.mode, pill.size, pill.content), (IslandMode::Idle, IslandSize { w: 180.0, h: 30.0, r: 15.0 }, None));
        let sliver = with(|i| i.idle_style = IdleStyle::Sliver);
        assert_eq!((sliver.mode, sliver.size), (IslandMode::Idle, IslandSize { w: 120.0, h: 5.0, r: 2.5 }));
        assert_eq!(with(|i| i.idle_style = IdleStyle::Hidden).mode, IslandMode::Hidden);
        assert_eq!(with(|i| (i.idle_style, i.hovering) = (IdleStyle::Hidden, true)).mode, IslandMode::Expanded, "hover zone stays");
    }
}
