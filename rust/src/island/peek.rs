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

    fn peek(key: &str, priority: i32, sticky: bool) -> PeekRequest {
        PeekRequest { kind: Kind::Media, key: key.into(), duration: Duration::from_secs(2), sticky, priority, payload: PeekPayload::none() }
    }

    #[test]
    fn peek_higher_priority_preempts_and_sticky_returns() {
        let t = Instant::now();
        let s = |n: f64| t + Duration::from_secs_f64(n);
        let mut q = PeekQueue::default();
        q.enqueue(peek("low", 10, true), s(0.0));
        assert!(q.tick(s(0.0)));
        q.enqueue(peek("high", 50, false), s(0.1));
        assert!(!q.tick(s(0.5)), "0.8 s gap between changes");
        assert!(q.tick(s(0.9)));
        assert_eq!(q.current.as_ref().unwrap().key, "high");
        assert!(q.tick(s(2.9)), "transient high ends");
        assert!(q.current.is_none());
        assert!(q.tick(s(3.8)), "preempted sticky comes back");
        assert_eq!(q.current.as_ref().unwrap().key, "low");
    }

}
