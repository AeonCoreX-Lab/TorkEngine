//! Frame-stamped input buffering with consume windows.
//!
//! The pattern: gameplay code rarely wants "was the button pressed
//! on exactly this frame?" — it wants "was jump pressed within the
//! last few frames, and has nobody used that press yet?" (jump
//! buffering, input leniency for combos, coyote-time companions).
//! Events are stamped with the frame they arrived on; consumers
//! query with a window and consumption marks the event used so one
//! press cannot fire two actions.
//!
//! Storage is a fixed-capacity ring: pushing past capacity
//! overwrites the oldest event and counts the drop, so a flooded
//! buffer degrades to "recent input only" instead of growing.

/// Gameplay action identifier (jump, fire, interact...). The game
/// assigns meanings; the buffer only compares equality.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ActionId(pub u32);

/// Press or release edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EventKind {
    Pressed,
    Released,
}

/// One buffered input edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputEvent {
    pub action: ActionId,
    pub kind: EventKind,
    /// Frame the event arrived on (caller's frame counter).
    pub frame: u64,
}

impl InputEvent {
    pub fn new(action: ActionId, kind: EventKind, frame: u64) -> InputEvent {
        InputEvent {
            action,
            kind,
            frame,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Slot {
    event: InputEvent,
    consumed: bool,
}

/// Fixed-capacity ring buffer of input events.
#[derive(Debug, Clone)]
pub struct InputBuffer {
    slots: Vec<Option<Slot>>,
    /// Next write position.
    head: usize,
    len: usize,
    dropped: u64,
}

impl InputBuffer {
    /// Capacity is clamped to at least 1.
    pub fn new(capacity: usize) -> InputBuffer {
        InputBuffer {
            slots: vec![None; capacity.max(1)],
            head: 0,
            len: 0,
            dropped: 0,
        }
    }

    pub fn capacity(&self) -> usize {
        self.slots.len()
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Events overwritten because the ring was full.
    pub fn dropped_count(&self) -> u64 {
        self.dropped
    }

    /// Record an event. Overwrites the oldest event when full.
    pub fn push(&mut self, event: InputEvent) {
        if self.len == self.slots.len() {
            self.dropped += 1;
        } else {
            self.len += 1;
        }
        self.slots[self.head] = Some(Slot {
            event,
            consumed: false,
        });
        self.head = (self.head + 1) % self.slots.len();
    }

    /// Slot indices from oldest to newest.
    fn order(&self) -> impl DoubleEndedIterator<Item = usize> {
        let cap = self.slots.len();
        let start = (self.head + cap - self.len) % cap;
        (0..self.len).map(move |i| (start + i) % cap)
    }

    /// All buffered events, oldest first (consumed or not).
    pub fn events(&self) -> Vec<InputEvent> {
        self.order()
            .filter_map(|i| self.slots[i].map(|s| s.event))
            .collect()
    }

    fn in_window(event_frame: u64, current_frame: u64, window_frames: u64) -> bool {
        // Future-stamped events (clock skew, replay) count as "now"
        // rather than being invisible.
        event_frame >= current_frame.saturating_sub(window_frames)
    }

    /// Newest unconsumed event of `kind` for `action` within
    /// `window_frames` of `current_frame`, without consuming it.
    pub fn peek(
        &self,
        action: ActionId,
        kind: EventKind,
        current_frame: u64,
        window_frames: u64,
    ) -> Option<InputEvent> {
        self.order().rev().find_map(|i| {
            let slot = self.slots[i]?;
            if !slot.consumed
                && slot.event.action == action
                && slot.event.kind == kind
                && Self::in_window(slot.event.frame, current_frame, window_frames)
            {
                Some(slot.event)
            } else {
                None
            }
        })
    }

    /// Like [`InputBuffer::peek`], but marks the event consumed so
    /// it cannot be matched again.
    pub fn consume(
        &mut self,
        action: ActionId,
        kind: EventKind,
        current_frame: u64,
        window_frames: u64,
    ) -> Option<InputEvent> {
        let idx = self.order().rev().find(|&i| {
            self.slots[i].map_or(false, |slot| {
                !slot.consumed
                    && slot.event.action == action
                    && slot.event.kind == kind
                    && Self::in_window(slot.event.frame, current_frame, window_frames)
            })
        })?;
        let slot = self.slots[idx].as_mut().unwrap();
        slot.consumed = true;
        Some(slot.event)
    }

    /// Consume the newest buffered press of `action` in the window.
    pub fn consume_press(
        &mut self,
        action: ActionId,
        current_frame: u64,
        window_frames: u64,
    ) -> Option<InputEvent> {
        self.consume(action, EventKind::Pressed, current_frame, window_frames)
    }

    /// True if an unconsumed press of `action` sits in the window.
    pub fn was_pressed(&self, action: ActionId, current_frame: u64, window_frames: u64) -> bool {
        self.peek(action, EventKind::Pressed, current_frame, window_frames)
            .is_some()
    }

    /// Drop every event older than `max_age_frames` relative to
    /// `current_frame`. Returns how many were dropped. Call once
    /// per frame to keep the ring holding only relevant input.
    pub fn expire(&mut self, current_frame: u64, max_age_frames: u64) -> usize {
        let cutoff = current_frame.saturating_sub(max_age_frames);
        let mut dropped = 0;
        for slot in self.slots.iter_mut() {
            if let Some(s) = slot {
                if s.event.frame < cutoff {
                    *slot = None;
                    dropped += 1;
                }
            }
        }
        if dropped > 0 {
            // Compact survivors to the front, preserving order.
            let survivors: Vec<Slot> = self
                .order()
                .filter_map(|i| self.slots[i])
                .collect();
            for slot in self.slots.iter_mut() {
                *slot = None;
            }
            self.len = survivors.len();
            for (i, s) in survivors.into_iter().enumerate() {
                self.slots[i] = Some(s);
            }
            self.head = self.len % self.slots.len();
        }
        dropped
    }

    pub fn clear(&mut self) {
        for slot in self.slots.iter_mut() {
            *slot = None;
        }
        self.head = 0;
        self.len = 0;
    }
}
