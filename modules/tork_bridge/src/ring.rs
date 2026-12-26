//! Fixed-capacity ring buffer.
//!
//! The bridge uses rings where a bounded queue with predictable
//! memory matters more than growth: submitted-frame summaries and
//! any producer/consumer hand-off that must never allocate after
//! startup. Capacity is fixed at construction; the buffer never
//! reallocates, which is what makes it safe on the per-frame path.

/// Bounded FIFO ring over one preallocated allocation.
///
/// `T: Copy` keeps push/pop branch-light and lets the storage be a
/// plain `Vec<Option<T>>` with no drop bookkeeping. For non-`Copy`
/// payloads, store a handle/index into an arena instead — that is
/// the pattern the rest of the bridge already follows.
#[derive(Debug)]
pub struct RingBuffer<T: Copy> {
    slots: Vec<Option<T>>,
    head: usize, // next slot to pop
    len: usize,
}

impl<T: Copy> RingBuffer<T> {
    /// Create a ring holding at most `capacity` items. A capacity of
    /// 0 is allowed and rejects every push (useful as a disabled
    /// queue) rather than panicking.
    pub fn with_capacity(capacity: usize) -> Self {
        Self { slots: vec![None; capacity], head: 0, len: 0 }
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

    pub fn is_full(&self) -> bool {
        self.len == self.slots.len()
    }

    /// Push, or hand the value back if the ring is full. Never
    /// overwrites silently — the caller decides the drop policy.
    pub fn try_push(&mut self, value: T) -> Result<(), T> {
        if self.is_full() {
            return Err(value);
        }
        let tail = (self.head + self.len) % self.slots.len();
        self.slots[tail] = Some(value);
        self.len += 1;
        Ok(())
    }

    /// Push, evicting and returning the oldest item when full.
    /// Returns `Some(value)` back only when capacity is 0.
    pub fn push_overwrite(&mut self, value: T) -> Option<T> {
        if self.slots.is_empty() {
            return Some(value);
        }
        if self.is_full() {
            let evicted = self.pop();
            // After the pop there is exactly one free slot.
            let _ = self.try_push(value);
            return evicted;
        }
        let _ = self.try_push(value);
        None
    }

    pub fn pop(&mut self) -> Option<T> {
        if self.len == 0 {
            return None;
        }
        let value = self.slots[self.head].take();
        self.head = (self.head + 1) % self.slots.len();
        self.len -= 1;
        value
    }

    pub fn peek(&self) -> Option<T> {
        if self.len == 0 {
            None
        } else {
            self.slots[self.head]
        }
    }

    /// Item `offset` positions behind the head (`0` = oldest).
    pub fn get(&self, offset: usize) -> Option<T> {
        if offset >= self.len {
            None
        } else {
            self.slots[(self.head + offset) % self.slots.len()]
        }
    }

    pub fn clear(&mut self) {
        for slot in &mut self.slots {
            *slot = None;
        }
        self.head = 0;
        self.len = 0;
    }

    /// Oldest-to-newest iterator; allocates nothing.
    pub fn iter(&self) -> impl Iterator<Item = T> + '_ {
        (0..self.len).map(move |i| self.get(i).expect("offset < len"))
    }
}
