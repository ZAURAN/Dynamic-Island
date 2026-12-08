//! Who is present in the island and what pops up (C# `ActivityHub`). UI thread only.

use super::peek::{PeekQueue, PeekRequest};
use super::Kind;
use std::collections::{HashMap, HashSet};
use std::time::Instant;

#[derive(Default)]
pub struct ActivityHub {
    presence: HashMap<Kind, (i32, u64)>,
    seq: u64,
    peeks: PeekQueue,
    changes: u64,
    requested_page: Option<Kind>,
    pulse: bool,
    redraw: bool,
    pinned: HashSet<Kind>,
    collapse: bool,
    intro: bool,
    privacy: (bool, bool),
}

impl ActivityHub {
    /// Publishes a kind's compact priority (`island::priority`); 0 removes it.
    pub fn set_presence(&mut self, kind: Kind, priority: i32) {
        let current = self.presence.get(&kind).map(|p| p.0);
        if priority <= 0 {
            if self.presence.remove(&kind).is_none() {
                return;
            }
        } else {
            if current == Some(priority) {
                return;
            }
            self.seq += 1;
            self.presence.insert(kind, (priority, self.seq));
        }
        self.changes += 1;
    }

    pub fn presence(&self, kind: Kind) -> i32 {
        self.presence.get(&kind).map_or(0, |p| p.0)
    }

    fn ranked(&self) -> Vec<Kind> {
        let mut v: Vec<(Kind, (i32, u64))> = self.presence.iter().map(|(k, p)| (*k, *p)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1));
        v.into_iter().map(|(k, _)| k).collect()
    }

    /// Highest priority; ties → most recently raised.
    pub fn primary(&self) -> Option<Kind> {
        self.ranked().first().copied()
    }

    /// Second by the same order (the bubble).
    pub fn secondary(&self) -> Option<Kind> {
        self.ranked().get(1).copied()
    }

    /// Shows at once when nothing outranks it; the same key replaces the payload in place.
    pub fn request_peek(&mut self, r: PeekRequest) {
        let (before, now) = (self.peeks.serial, Instant::now());
        self.peeks.enqueue(r, now);
        self.peeks.tick(now);
        self.count_peek_change(before);
    }

    pub fn dismiss_peek(&mut self, key: &str) {
        let (before, now) = (self.peeks.serial, Instant::now());
        self.peeks.dismiss(key, now);
        self.peeks.tick(now);
        self.count_peek_change(before);
    }

    fn count_peek_change(&mut self, before: u64) {
        if self.peeks.serial != before {
            self.changes += 1;
        }
    }

    pub fn current_peek(&self) -> Option<&PeekRequest> {
        self.peeks.current.as_ref()
    }

    /// Advances the peek queue; true if the current peek changed.
    pub fn tick(&mut self, now: Instant) -> bool {
        let changed = self.peeks.tick(now);
        if changed {
            self.changes += 1;
        }
        changed
    }

    /// Bumped on every real presence or current-peek change: the window recomputes when it moves.
    pub fn changes(&self) -> u64 {
        self.changes
    }

    /// Bumped whenever the current peek is replaced (same key with a new payload too).
    pub fn peek_serial(&self) -> u64 {
        self.peeks.serial
    }

    /// Opens this kind's page (expanded), e.g. the chat hotkey, a bubble click. C# `IslandWindow.ExpandTo`.
    pub fn request_page(&mut self, kind: Kind) {
        self.requested_page = Some(kind);
        self.changes += 1;
    }

    pub fn take_requested_page(&mut self) -> Option<Kind> {
        self.requested_page.take()
    }

    /// `kind` keeps the expanded island open (chat typing, a shelf drag, demos) until it unpins; pins of different
    /// kinds don't undo each other. C# `SetPinned`.
    pub fn set_pinned(&mut self, kind: Kind, pinned: bool) {
        let changed = if pinned { self.pinned.insert(kind) } else { self.pinned.remove(&kind) };
        if changed {
            self.changes += 1;
        }
    }

    /// Any kind pins the island.
    pub fn pinned(&self) -> bool {
        !self.pinned.is_empty()
    }

    /// Closes the expanded island now; the cursor has to leave before hovering opens it again. C# `Collapse`.
    pub fn collapse(&mut self) {
        self.collapse = true;
        self.changes += 1;
    }

    pub fn take_collapse(&mut self) -> bool {
        std::mem::take(&mut self.collapse)
    }

    /// First-run entrance: the island grows from a point with a bounce. C# `PlayIntro`.
    pub fn intro(&mut self) {
        self.intro = true;
        self.changes += 1;
    }

    pub fn take_intro(&mut self) -> bool {
        std::mem::take(&mut self.intro)
    }

    /// The orange mic and green camera dots at the right of the shape; the island widens around them. C# `SetPrivacyDots`.
    pub fn set_privacy(&mut self, mic: bool, cam: bool) {
        if self.privacy != (mic, cam) {
            self.privacy = (mic, cam);
            self.changes += 1;
        }
    }

    pub fn privacy(&self) -> (bool, bool) {
        self.privacy
    }

    /// The timer's «done» alert: the whole figure swells 1→1.04 three times and glows orange. C# `Alert`.
    pub fn pulse(&mut self) {
        self.pulse = true;
    }

    pub fn take_pulse(&mut self) -> bool {
        std::mem::take(&mut self.pulse)
    }

    /// Asks for a frame without any state change (new data inside a feature).
    pub fn redraw(&mut self) {
        self.redraw = true;
    }

    pub fn take_redraw(&mut self) -> bool {
        std::mem::take(&mut self.redraw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::island::peek::PeekPayload;
    use crate::island::priority::*;
    use std::time::Duration;

    #[test]
    fn primary_and_secondary_follow_priority() {
        let mut hub = ActivityHub::default();
        hub.set_presence(Kind::Media, MEDIA_PLAYING);
        hub.set_presence(Kind::Agents, AGENT_WORKING);
        hub.set_presence(Kind::Timer, TIMER_RUNNING);
        assert_eq!((hub.primary(), hub.secondary()), (Some(Kind::Agents), Some(Kind::Media)));
        hub.set_presence(Kind::Timer, TIMER_FINISHED);
        assert_eq!((hub.primary(), hub.secondary()), (Some(Kind::Timer), Some(Kind::Agents)));
    }

    #[test]
    fn tie_goes_to_the_most_recently_raised() {
        let mut hub = ActivityHub::default();
        hub.set_presence(Kind::Timer, 50);
        hub.set_presence(Kind::Media, 50);
        assert_eq!((hub.primary(), hub.secondary()), (Some(Kind::Media), Some(Kind::Timer)));
        hub.set_presence(Kind::Timer, 0);
        hub.set_presence(Kind::Timer, 50);
        assert_eq!(hub.primary(), Some(Kind::Timer));
    }

    #[test]
    fn zero_removes_and_empty_hub_has_no_primary() {
        let mut hub = ActivityHub::default();
        assert_eq!(hub.primary(), None);
        hub.set_presence(Kind::Media, MEDIA_PAUSED);
        assert_eq!((hub.primary(), hub.secondary()), (Some(Kind::Media), None));
        hub.set_presence(Kind::Media, NONE);
        assert_eq!((hub.primary(), hub.secondary()), (None, None));
    }

    #[test]
    fn changes_only_on_real_presence_change() {
        let mut hub = ActivityHub::default();
        hub.set_presence(Kind::Media, 60);
        hub.set_presence(Kind::Media, 60);
        assert_eq!(hub.changes(), 1);
        hub.set_presence(Kind::Media, 20);
        hub.set_presence(Kind::Agents, 0); // was never present
        assert_eq!(hub.changes(), 2);
    }

    #[test]
    fn request_peek_shows_at_once_and_counts_payload_replacement() {
        let mut hub = ActivityHub::default();
        let peek = |text: &str| PeekRequest { kind: Kind::Media, key: "media".into(), duration: Duration::from_secs(3), sticky: false, priority: 60, payload: PeekPayload::new(text.to_string()) };
        hub.request_peek(peek("a"));
        assert_eq!(hub.current_peek().map(|p| p.key.as_str()), Some("media"));
        assert_eq!(hub.changes(), 1);
        hub.request_peek(peek("b"));
        assert_eq!(hub.current_peek().and_then(|p| p.payload.get::<String>()).map(String::as_str), Some("b"));
        assert_eq!(hub.changes(), 2);
        hub.dismiss_peek("media");
        assert!(hub.current_peek().is_none());
        assert_eq!(hub.changes(), 3);
    }

    #[test]
    fn pins_of_different_kinds_do_not_undo_each_other() {
        let mut hub = ActivityHub::default();
        hub.set_pinned(Kind::Chat, true);
        hub.set_pinned(Kind::Shelf, true);
        hub.set_pinned(Kind::Shelf, false);
        assert!(hub.pinned(), "the chat still holds it");
        hub.set_pinned(Kind::Chat, false);
        assert!(!hub.pinned());
    }
}
