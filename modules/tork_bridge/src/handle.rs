//! Generational handles.
//!
//! A [`Handle`] is an index plus a generation counter. When an entity
//! is despawned its slot goes back on the free list and the slot's
//! generation is bumped, so a stale handle kept by game code (or by a
//! batch that was queued before the despawn) can never silently alias
//! the new entity that reuses the slot: [`HandleAllocator::is_alive`]
//! rejects it.
//!
//! Handles pack into a single `u64` (`generation << 32 | index`) so
//! they cross the C ABI and sit in contiguous arrays with no padding.

/// Generational entity handle. `#[repr(C)]` and 8 bytes, so arrays of
/// handles have the same layout on both sides of the FFI boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct Handle {
    pub index: u32,
    pub generation: u32,
}

impl Handle {
    /// Sentinel that never refers to a live entity (generation 0 is
    /// never issued; the first generation of every slot is 1).
    pub const INVALID: Handle = Handle { index: u32::MAX, generation: 0 };

    pub fn is_valid(self) -> bool {
        self.generation != 0 && self.index != u32::MAX
    }

    /// Pack into one `u64`: high 32 bits generation, low 32 bits index.
    pub fn to_bits(self) -> u64 {
        ((self.generation as u64) << 32) | self.index as u64
    }

    pub fn from_bits(bits: u64) -> Handle {
        Handle { index: bits as u32, generation: (bits >> 32) as u32 }
    }
}

impl Default for Handle {
    fn default() -> Self {
        Handle::INVALID
    }
}

/// Allocator that issues and recycles generational handles.
///
/// Storage is preallocated with [`HandleAllocator::with_capacity`];
/// allocation reuses freed slots before growing, so steady-state
/// spawn/despawn churn does not allocate once capacity is reached.
#[derive(Debug)]
pub struct HandleAllocator {
    /// Current generation per slot; 0 means "never issued".
    generations: Vec<u32>,
    alive: Vec<bool>,
    free: Vec<u32>,
    alive_count: usize,
}

impl HandleAllocator {
    pub fn new() -> Self {
        Self::with_capacity(0)
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            generations: Vec::with_capacity(capacity),
            alive: Vec::with_capacity(capacity),
            free: Vec::with_capacity(capacity),
            alive_count: 0,
        }
    }

    /// Issue a handle, reusing a freed slot when one is available.
    pub fn alloc(&mut self) -> Handle {
        if let Some(index) = self.free.pop() {
            let i = index as usize;
            self.alive[i] = true;
            self.alive_count += 1;
            return Handle { index, generation: self.generations[i] };
        }
        let index = self.generations.len() as u32;
        self.generations.push(1);
        self.alive.push(true);
        self.alive_count += 1;
        Handle { index, generation: 1 }
    }

    /// Retire a handle. Returns `false` for stale, already-freed, or
    /// never-issued handles; the slot's generation is bumped so every
    /// outstanding copy of the old handle becomes stale immediately.
    pub fn free(&mut self, handle: Handle) -> bool {
        if !self.is_alive(handle) {
            return false;
        }
        let i = handle.index as usize;
        self.alive[i] = false;
        // Skip 0 on wrap so INVALID can never be reissued.
        self.generations[i] = self.generations[i].wrapping_add(1).max(1);
        self.free.push(handle.index);
        self.alive_count -= 1;
        true
    }

    pub fn is_alive(&self, handle: Handle) -> bool {
        handle.is_valid()
            && (handle.index as usize) < self.generations.len()
            && self.alive[handle.index as usize]
            && self.generations[handle.index as usize] == handle.generation
    }

    pub fn alive_count(&self) -> usize {
        self.alive_count
    }

    /// Total slots ever created (live + free). Capacity headroom for
    /// the zero-allocation guarantee is `capacity() - slot_count()`
    /// plus the free list.
    pub fn slot_count(&self) -> usize {
        self.generations.len()
    }

    pub fn capacity(&self) -> usize {
        self.generations.capacity()
    }
}

impl Default for HandleAllocator {
    fn default() -> Self {
        Self::new()
    }
}
