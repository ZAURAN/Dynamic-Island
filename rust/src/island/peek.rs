//! The peek queue (C# `PeekQueue`): one peek at a time, priority order, 0.8 s between changes.

use super::Kind;
use std::any::Any;
use std::fmt;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Whatever the feature needs to draw its peek; it reads it back with `get::<T>()`.
#[derive(Clone, Default)]
pub struct PeekPayload(Option<Rc<dyn Any>>);

impl PeekPayload {
    pub fn new<T: 'static>(value: T) -> Self {
        Self(Some(Rc::new(value)))
    }

    pub fn none() -> Self {
        Self(None)
    }

    pub fn get<T: 'static>(&self) -> Option<&T> {
        self.0.as_deref()?.downcast_ref()
    }
}

impl fmt::Debug for PeekPayload {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(if self.0.is_some() { "PeekPayload(..)" } else { "PeekPayload(none)" })
    }
}

/// A temporary peek. `sticky` = shown until dismissed, `duration` ignored. Same `key` replaces.
#[derive(Clone, Debug)]
pub struct PeekRequest {
    pub kind: Kind,
    pub key: String,
    pub duration: Duration,
    pub sticky: bool,
    pub priority: i32,
    pub payload: PeekPayload,
}

/// One peek at a time in priority order, at least 0.8 s between changes; a higher priority replaces a lower one.
#[derive(Default)]
pub struct PeekQueue {
    pub current: Option<PeekRequest>,
    queue: Vec<PeekRequest>,
    shown_at: Option<Instant>,
    last_change: Option<Instant>,
    /// Bumped whenever `current` is replaced, cleared or switched.
    pub serial: u64,
}

impl PeekQueue {
    const MIN_GAP: Duration = Duration::from_millis(800);

    fn insert(&mut self, r: PeekRequest) {
        let i = self.queue.iter().position(|q| q.priority < r.priority).unwrap_or(self.queue.len());
        self.queue.insert(i, r);
    }

    /// Nothing shown and nothing waiting.
    pub fn is_empty(&self) -> bool {
        self.current.is_none() && self.queue.is_empty()
    }

    pub fn enqueue(&mut self, r: PeekRequest, now: Instant) {
        if self.current.as_ref().is_some_and(|c| c.key == r.key) {
            self.current = Some(r);
            self.shown_at = Some(now);
            self.serial += 1;
        } else if let Some(i) = self.queue.iter().position(|q| q.key == r.key) {
            self.queue[i] = r;
        } else {
            self.insert(r);
        }
    }

    pub fn dismiss(&mut self, key: &str, now: Instant) {
        self.queue.retain(|q| q.key != key);
        if self.current.as_ref().is_some_and(|c| c.key == key) {
            self.current = None;
            self.last_change = Some(now);
            self.serial += 1;
        }
    }

    /// True if `current` changed.
    pub fn tick(&mut self, now: Instant) -> bool {
        let mut changed = false;
        if let (Some(c), Some(at)) = (&self.current, self.shown_at) {
            if !c.sticky && now - at >= c.duration {
                self.current = None;
                self.last_change = Some(now);
                self.serial += 1;
                changed = true;
            }
        }
        if self.queue.is_empty() || self.last_change.is_some_and(|t| now - t < Self::MIN_GAP) {
            return changed;
        }
        if let Some(c) = &self.current {
            if self.queue[0].priority <= c.priority {
                return changed;
            }
            if c.sticky {
                let back = c.clone();
                self.insert(back);
            }
        }
        self.current = Some(self.queue.remove(0));
        self.shown_at = Some(now);
        self.last_change = Some(now);
        self.serial += 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    thread_local! { static T0: Instant = Instant::now(); }

    fn at(seconds: f64) -> Instant {
        T0.with(|t| *t + Duration::from_secs_f64(seconds))
    }

    fn p(key: &str, seconds: f64, priority: i32, sticky: bool, payload: i32) -> PeekRequest {
        PeekRequest { kind: Kind::Media, key: key.into(), duration: Duration::from_secs_f64(seconds), sticky, priority, payload: PeekPayload::new(payload) }
    }

    fn key(q: &PeekQueue) -> Option<&str> {
        q.current.as_ref().map(|c| c.key.as_str())
    }

    fn payload(q: &PeekQueue) -> Option<i32> {
        q.current.as_ref().and_then(|c| c.payload.get::<i32>().copied())
    }

    #[test]
    fn shows_then_expires_after_duration() {
        let mut q = PeekQueue::default();
        q.enqueue(p("a", 2.0, 10, false, 0), at(0.0));
        assert!(q.tick(at(0.0)));
        assert_eq!(key(&q), Some("a"));
        assert!(!q.tick(at(1.9)));
        assert!(q.tick(at(2.0)));
        assert!(q.current.is_none() && q.is_empty());
    }

    #[test]
    fn same_key_as_current_replaces_payload_and_restarts_timer() {
        let mut q = PeekQueue::default();
        q.enqueue(p("vol", 1.5, 10, false, 10), at(0.0));
        q.tick(at(0.0));
        q.enqueue(p("vol", 1.5, 10, false, 20), at(1.0));
        q.tick(at(1.0));
        assert_eq!(payload(&q), Some(20));
        q.tick(at(2.0));
        assert_eq!(payload(&q), Some(20), "would have expired at 1.5 without the restart");
        q.tick(at(2.5));
        assert!(q.current.is_none());
        q.tick(at(10.0));
        assert!(q.current.is_none(), "nothing was queued behind it");
    }

    #[test]
    fn same_key_already_queued_is_replaced_in_place() {
        let mut q = PeekQueue::default();
        q.enqueue(p("x", 1.0, 10, false, 0), at(0.0));
        q.tick(at(0.0));
        q.enqueue(p("track", 3.0, 10, false, 1), at(0.0));
        q.enqueue(p("track", 3.0, 10, false, 2), at(0.0));
        q.tick(at(1.0));
        q.tick(at(1.8));
        assert_eq!(payload(&q), Some(2));
        q.tick(at(4.8));
        q.tick(at(5.6));
        assert!(q.current.is_none() && q.is_empty());
    }

    #[test]
    fn next_peek_waits_at_least_0_8_s() {
        let mut q = PeekQueue::default();
        q.enqueue(p("a", 1.0, 10, false, 0), at(0.0));
        q.enqueue(p("b", 1.0, 10, false, 0), at(0.0));
        q.tick(at(0.0));
        q.tick(at(1.0));
        assert!(q.current.is_none());
        assert!(!q.tick(at(1.7)));
        assert!(q.current.is_none() && !q.is_empty());
        assert!(q.tick(at(1.8)));
        assert_eq!(key(&q), Some("b"));
    }

    #[test]
    fn higher_priority_jumps_the_queue() {
        let mut q = PeekQueue::default();
        q.enqueue(p("cur", 1.0, 10, false, 0), at(0.0));
        q.tick(at(0.0));
        q.enqueue(p("low", 1.0, 20, false, 0), at(0.0));
        q.enqueue(p("high", 1.0, 90, false, 0), at(0.0));
        q.tick(at(1.0));
        q.tick(at(1.8));
        assert_eq!(key(&q), Some("high"));
    }

    #[test]
    fn higher_priority_preempts_a_lower_current_but_not_faster_than_0_8_s() {
        let mut q = PeekQueue::default();
        q.enqueue(p("track", 3.0, 60, false, 0), at(0.0));
        q.tick(at(0.0));
        q.enqueue(p("perm", 0.0, 100, true, 0), at(0.3));
        q.tick(at(0.3));
        assert_eq!(key(&q), Some("track"));
        q.tick(at(0.8));
        assert_eq!(key(&q), Some("perm"));
    }

    #[test]
    fn sticky_stays_until_dismissed_and_equal_priority_does_not_preempt_it() {
        let mut q = PeekQueue::default();
        q.enqueue(p("perm", 0.0, 100, true, 0), at(0.0));
        q.tick(at(0.0));
        q.enqueue(p("perm2", 1.0, 100, false, 0), at(0.0));
        q.tick(at(60.0));
        assert_eq!(key(&q), Some("perm"));
        q.dismiss("perm", at(60.0));
        assert!(q.current.is_none());
        q.tick(at(60.5));
        assert!(q.current.is_none());
        q.tick(at(60.8));
        assert_eq!(key(&q), Some("perm2"));
    }

    #[test]
    fn preempted_sticky_comes_back_after_the_higher_one() {
        let mut q = PeekQueue::default();
        q.enqueue(p("timer-done", 0.0, 90, true, 0), at(0.0));
        q.tick(at(0.0));
        q.enqueue(p("perm", 0.0, 100, true, 0), at(1.0));
        q.tick(at(1.0));
        assert_eq!(key(&q), Some("perm"));
        q.dismiss("perm", at(1.0));
        q.tick(at(2.0));
        assert_eq!(key(&q), Some("timer-done"));
    }

    #[test]
    fn dismiss_removes_a_queued_request() {
        let mut q = PeekQueue::default();
        q.enqueue(p("a", 1.0, 10, false, 0), at(0.0));
        q.tick(at(0.0));
        q.enqueue(p("b", 1.0, 10, false, 0), at(0.0));
        q.dismiss("b", at(0.0));
        q.tick(at(5.0));
        assert!(q.current.is_none() && q.is_empty());
    }
}
