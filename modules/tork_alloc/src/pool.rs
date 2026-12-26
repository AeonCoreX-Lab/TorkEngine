//! Fixed-capacity object pool.
//!
//! All slots are reserved at construction; [`FixedPool::alloc`] and
//! [`FixedPool::free`] never touch the heap afterwards and are O(1)
//! (free-list). When the pool is full, `alloc` returns `None` instead
//! of growing — the caller decides whether that is an error, a spawn
//! cap, or a reason to recycle the oldest entry.
//!
//! Ids are plain slot indices: after a free, the slot may be reused by
//! a later `alloc`, so a stale [`PoolId`] can silently name a different
//! object. When stale detection matters, use
//! [`crate::handle::GenerationalAllocator`] instead.

/// Slot index inside a [`FixedPool`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PoolId(pub u32);

impl PoolId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// Fixed-capacity pool of `T`.
pub struct FixedPool<T> {
    slots: Vec<Option<T>>,
    free: Vec<u32>,
    len: usize,
}

impl<T> FixedPool<T> {
    /// Reserve `capacity` slots up front.
    pub fn new(capacity: usize) -> Self {
        Self {
            slots: (0..capacity).map(|_| None).collect(),
            // Reversed so the first alloc gets slot 0.
            free: (0..capacity as u32).rev().collect(),
            len: 0,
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

    pub fn is_full(&self) -> bool {
        self.free.is_empty()
    }

    pub fn free_count(&self) -> usize {
        self.free.len()
    }

    /// Insert `value`; `None` (and the value back) when full.
    pub fn alloc(&mut self, value: T) -> Result<PoolId, T> {
        match self.free.pop() {
            Some(index) => {
                self.slots[index as usize] = Some(value);
                self.len += 1;
                Ok(PoolId(index))
            }
            None => Err(value),
        }
    }

    /// Remove and return the value at `id`; `None` if already free or
    /// out of range (double-free is a no-op, not UB).
    pub fn free(&mut self, id: PoolId) -> Option<T> {
        let slot = self.slots.get_mut(id.index())?;
        let value = slot.take()?;
        self.free.push(id.0);
        self.len -= 1;
        Some(value)
    }

    pub fn get(&self, id: PoolId) -> Option<&T> {
        self.slots.get(id.index()).and_then(|s| s.as_ref())
    }

    pub fn get_mut(&mut self, id: PoolId) -> Option<&mut T> {
        self.slots.get_mut(id.index()).and_then(|s| s.as_mut())
    }

    pub fn contains(&self, id: PoolId) -> bool {
        self.get(id).is_some()
    }

    /// Drop every value and restore the full free list. Capacity and
    /// the slot allocation are kept.
    pub fn clear(&mut self) {
        for slot in &mut self.slots {
            *slot = None;
        }
        self.free.clear();
        self.free.extend((0..self.slots.len() as u32).rev());
        self.len = 0;
    }

    /// Iterate live `(id, value)` pairs in slot order.
    pub fn iter(&self) -> impl Iterator<Item = (PoolId, &T)> {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(i, s)| s.as_ref().map(|v| (PoolId(i as u32), v)))
    }

    /// Iterate live `(id, value)` pairs mutably, in slot order.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (PoolId, &mut T)> {
        self.slots
            .iter_mut()
            .enumerate()
            .filter_map(|(i, s)| s.as_mut().map(|v| (PoolId(i as u32), v)))
    }
}
