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

/// hidden → Hidden; hover/pin/force → Expanded (page = requested ?? primary ?? Media); peek → Peek; primary → Compact (+ bubble); else idle by style.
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
    if let Some(kind) = i.primary {
        return v(IslandMode::Compact, Some(kind), compact(i.compact_content_w), i.secondary);
    }
    match i.idle_style {
        IdleStyle::Sliver => v(IslandMode::Idle, None, IDLE_SLIVER, None),
        IdleStyle::Hidden => v(IslandMode::Hidden, None, HIDDEN, None),
        IdleStyle::Pill => v(IslandMode::Idle, None, IDLE_PILL, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presenter_priority_order() {
        let mut i = PresenterInput { compact_content_w: 320.0, expanded_page_h: 300.0, ..Default::default() };
        assert_eq!(compute(&i).size, IDLE_PILL);
        i.primary = Some(Kind::Media);
        i.secondary = Some(Kind::Agents);
        let c = compute(&i);
        assert_eq!((c.mode, c.bubble), (IslandMode::Compact, Some(Kind::Agents)));
        i.peek = Some(Kind::Volume);
        assert_eq!(compute(&i).mode, IslandMode::Peek);
        i.hovering = true;
        let e = compute(&i);
        assert_eq!((e.mode, e.content, e.bubble), (IslandMode::Expanded, Some(Kind::Media), None));
        i.hidden_by_fullscreen = true;
        assert_eq!(compute(&i).mode, IslandMode::Hidden);
    }
}
