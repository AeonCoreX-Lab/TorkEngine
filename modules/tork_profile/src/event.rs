//! Event types and the fixed-capacity ring buffer that stores them.
//!
//! The ring buffer is the profiler's memory bound: it never grows,
//! and when full it overwrites the oldest event and counts the drop,
//! so a long capture degrades to "most recent N events" instead of
//! unbounded allocation in the hot path.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EventKind {
    /// A completed scoped zone (duration known at record time).
    Zone { dur_ns: u64, depth: u32 },
    /// A frame boundary; `dur_ns` is the time since the previous
    /// frame marker (0 for the first).
    Frame { index: u64, dur_ns: u64 },
    /// A counter sample (also aggregated into counter stats).
    Counter { value: f64 },
}

#[derive(Clone, Copy, Debug)]
pub struct Event {
    pub name: &'static str,
    /// Nanoseconds since the profiler was created.
    pub start_ns: u64,
    pub thread_id: u32,
    pub kind: EventKind,
}

pub struct RingBuffer {
    slots: Vec<Option<Event>>,
    /// Next write position.
    head: usize,
    len: usize,
    dropped: u64,
}

impl RingBuffer {
    pub fn new(capacity: usize) -> Self {
        RingBuffer {
            slots: vec![None; capacity.max(1)],
            head: 0,
            len: 0,
            dropped: 0,
        }
    }

    pub fn push(&mut self, event: Event) {
        if self.len == self.slots.len() {
            self.dropped += 1;
        } else {
            self.len += 1;
        }
        self.slots[self.head] = Some(event);
        self.head = (self.head + 1) % self.slots.len();
    }

    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn capacity(&self) -> usize {
        self.slots.len()
    }
    /// Events overwritten because the buffer was full.
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    pub fn clear(&mut self) {
        for slot in &mut self.slots {
            *slot = None;
        }
        self.head = 0;
        self.len = 0;
        self.dropped = 0;
    }

    /// Events oldest-first.
    pub fn iter(&self) -> impl Iterator<Item = &Event> {
        let cap = self.slots.len();
        let start = (self.head + cap - self.len) % cap;
        (0..self.len).map(move |i| {
            self.slots[(start + i) % cap]
                .as_ref()
                .expect("ring buffer slot within len is filled")
        })
    }
}
