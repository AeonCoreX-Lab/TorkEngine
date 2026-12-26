//! Bump-pointer arena allocator.
//!
//! Allocations carve disjoint regions out of large chunks; there is no
//! per-allocation free. [`Arena::reset`] (or [`Arena::rewind`] to a
//! [`Mark`]) reclaims everything at once and keeps the chunks, so a
//! warmed-up arena performs no heap allocation as long as each frame's
//! working set fits the reserved chunks.
//!
//! Values placed in the arena are never dropped: only `Copy` types are
//! accepted, and byte slices have unspecified contents after a reset
//! (use [`Arena::alloc_bytes_zeroed`] when zeroes are required).

use std::cell::{Cell, UnsafeCell};

/// Snapshot of arena usage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArenaStats {
    /// Bytes handed out since the last reset (including alignment padding).
    pub used_bytes: usize,
    /// Total chunk capacity reserved from the heap.
    pub reserved_bytes: usize,
    /// Number of chunks currently held.
    pub chunk_count: usize,
    /// Allocations served since creation.
    pub alloc_count: u64,
    /// High-water mark of `used_bytes`.
    pub peak_used_bytes: usize,
}

/// A checkpoint that [`Arena::rewind`] can return to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark {
    chunk: usize,
    offset: usize,
    used_bytes: usize,
}

struct Chunk {
    // Zero-initialised at creation; only ever written through handed-out
    // regions, so every byte stays initialised. The buffer never moves
    // or resizes after creation, so pointers into it stay valid even
    // when the outer chunk list grows.
    buf: Vec<u8>,
    /// Offset of the first usable byte (aligned to `align` at creation).
    start: usize,
}

impl Chunk {
    fn new(capacity: usize, align: usize) -> Self {
        let buf = vec![0u8; capacity + align];
        let base = buf.as_ptr() as usize;
        let start = align_up(base, align) - base;
        Self { buf, start }
    }

    fn usable(&self) -> usize {
        self.buf.len() - self.start
    }
}

fn align_up(value: usize, align: usize) -> usize {
    debug_assert!(align.is_power_of_two());
    value.checked_add(align - 1).map_or(usize::MAX, |v| v & !(align - 1))
}

/// Bump arena. `Send` but not `Sync`: use one arena per thread (see
/// [`crate::scratch`] for the per-frame pattern).
pub struct Arena {
    chunks: UnsafeCell<Vec<Chunk>>,
    chunk_bytes: usize,
    cur: Cell<usize>,
    offset: Cell<usize>,
    used: Cell<usize>,
    peak_used: Cell<usize>,
    alloc_count: Cell<u64>,
}

impl Arena {
    /// Create an arena that grows in chunks of at least `chunk_bytes`.
    /// No heap allocation happens until the first allocation.
    pub fn new(chunk_bytes: usize) -> Self {
        Self {
            chunks: UnsafeCell::new(Vec::new()),
            chunk_bytes: chunk_bytes.max(64),
            cur: Cell::new(0),
            offset: Cell::new(0),
            used: Cell::new(0),
            peak_used: Cell::new(0),
            alloc_count: Cell::new(0),
        }
    }

    /// Create an arena with one chunk of `capacity` bytes reserved now
    /// (the warmup step that makes later frames allocation-free).
    pub fn with_capacity(capacity: usize) -> Self {
        let arena = Self::new(capacity);
        if capacity > 0 {
            // SAFETY: no references into chunks exist yet.
            unsafe { (*arena.chunks.get()).push(Chunk::new(capacity, 16)) };
        }
        arena
    }

    /// Allocate `size` bytes with the given alignment. Contents are
    /// unspecified (zero on first use of a chunk, stale after reset).
    /// Returns `None` only on capacity overflow.
    pub fn alloc_bytes(&self, size: usize, align: usize) -> Option<&mut [u8]> {
        assert!(align.is_power_of_two(), "alignment must be a power of two");
        if size == 0 {
            return Some(&mut []);
        }
        size.checked_add(align)?;
        // SAFETY: `chunks` is only mutated here (push) and in
        // reset/rewind (&mut self). A push may reallocate the Vec but
        // never moves chunk buffers, and carved regions are disjoint,
        // so previously returned references stay valid and unaliased.
        // Arena is !Sync, so no concurrent access is possible.
        let chunks = unsafe { &mut *self.chunks.get() };
        loop {
            if self.cur.get() < chunks.len() {
                let chunk = &chunks[self.cur.get()];
                let base = chunk.buf.as_ptr() as usize + chunk.start;
                let pos = align_up(base + self.offset.get(), align);
                let padding = pos - (base + self.offset.get());
                if padding + size <= chunk.usable() - self.offset.get() {
                    let ptr = pos as *mut u8;
                    self.offset.set(self.offset.get() + padding + size);
                    self.note_alloc(padding + size);
                    // SAFETY: region is inside the chunk, disjoint from
                    // every other live region, and initialised.
                    return Some(unsafe { std::slice::from_raw_parts_mut(ptr, size) });
                }
                // Does not fit here; try the next retained chunk.
                self.cur.set(self.cur.get() + 1);
                self.offset.set(0);
                continue;
            }
            // Grow: one new chunk big enough for this request.
            let capacity = self.chunk_bytes.max(size);
            chunks.push(Chunk::new(capacity, align.max(16)));
        }
    }

    /// Like [`Arena::alloc_bytes`], but the returned bytes are zeroed.
    pub fn alloc_bytes_zeroed(&self, size: usize, align: usize) -> Option<&mut [u8]> {
        let bytes = self.alloc_bytes(size, align)?;
        bytes.fill(0);
        Some(bytes)
    }

    /// Copy `value` into the arena. `T: Copy` because arena values are
    /// never dropped.
    pub fn alloc<T: Copy>(&self, value: T) -> &mut T {
        if std::mem::size_of::<T>() == 0 {
            // SAFETY: dangling pointer is aligned for T; writing and
            // referencing a ZST accesses no memory.
            let ptr = std::ptr::NonNull::<T>::dangling().as_ptr();
            unsafe {
                ptr.write(value);
                return &mut *ptr;
            }
        }
        let bytes = self
            .alloc_bytes(std::mem::size_of::<T>(), std::mem::align_of::<T>())
            .expect("arena capacity overflow");
        let ptr = bytes.as_mut_ptr() as *mut T;
        // SAFETY: ptr is aligned, sized for T, and exclusively ours.
        unsafe {
            ptr.write(value);
            &mut *ptr
        }
    }

    /// Copy a slice into the arena.
    pub fn alloc_slice<T: Copy>(&self, slice: &[T]) -> &mut [T] {
        if slice.is_empty() {
            return &mut [];
        }
        let bytes = self
            .alloc_bytes(
                std::mem::size_of_val(slice),
                std::mem::align_of::<T>(),
            )
            .expect("arena capacity overflow");
        let ptr = bytes.as_mut_ptr() as *mut T;
        // SAFETY: ptr is aligned and sized for slice.len() elements.
        unsafe {
            std::ptr::copy_nonoverlapping(slice.as_ptr(), ptr, slice.len());
            std::slice::from_raw_parts_mut(ptr, slice.len())
        }
    }

    /// Copy a string into the arena.
    pub fn alloc_str(&self, s: &str) -> &str {
        let bytes = self.alloc_slice(s.as_bytes());
        // SAFETY: bytes are an exact copy of valid UTF-8.
        unsafe { std::str::from_utf8_unchecked(bytes) }
    }

    /// Reserve space for `count` copies of `value` (e.g. a scratch
    /// buffer to fill by index).
    pub fn alloc_filled<T: Copy>(&self, count: usize, value: T) -> &mut [T] {
        if count == 0 {
            return &mut [];
        }
        if std::mem::size_of::<T>() == 0 {
            // SAFETY: aligned dangling pointer; ZST elements occupy no
            // memory, so the slice is valid for any count.
            let ptr = std::ptr::NonNull::<T>::dangling().as_ptr();
            return unsafe { std::slice::from_raw_parts_mut(ptr, count) };
        }
        let bytes = self
            .alloc_bytes(count * std::mem::size_of::<T>(), std::mem::align_of::<T>())
            .expect("arena capacity overflow");
        let ptr = bytes.as_mut_ptr() as *mut T;
        // SAFETY: ptr is aligned and sized for count elements.
        unsafe {
            for i in 0..count {
                ptr.add(i).write(value);
            }
            std::slice::from_raw_parts_mut(ptr, count)
        }
    }

    fn note_alloc(&self, bytes: usize) {
        let used = self.used.get() + bytes;
        self.used.set(used);
        if used > self.peak_used.get() {
            self.peak_used.set(used);
        }
        self.alloc_count.set(self.alloc_count.get() + 1);
    }

    /// Current checkpoint; pass to [`Arena::rewind`] to reclaim
    /// everything allocated after it.
    pub fn mark(&self) -> Mark {
        Mark {
            chunk: self.cur.get(),
            offset: self.offset.get(),
            used_bytes: self.used.get(),
        }
    }

    /// Reclaim everything allocated after `mark`. Chunks are kept.
    /// Requires `&mut self`, so no handed-out reference can be live.
    pub fn rewind(&mut self, mark: Mark) {
        self.cur.set(mark.chunk);
        self.offset.set(mark.offset);
        self.used.set(mark.used_bytes);
    }

    /// Reclaim everything; chunks are kept for reuse.
    pub fn reset(&mut self) {
        self.cur.set(0);
        self.offset.set(0);
        self.used.set(0);
    }

    /// Drop all chunks, returning memory to the heap.
    pub fn release(&mut self) {
        self.reset();
        self.chunks.get_mut().clear();
        self.chunks.get_mut().shrink_to_fit();
    }

    pub fn stats(&self) -> ArenaStats {
        // SAFETY: shared read; Arena is !Sync and no &mut borrow of the
        // chunk list can be live while &self is held by the caller in
        // safe code paths that respect the documented contract.
        let chunks = unsafe { &*self.chunks.get() };
        ArenaStats {
            used_bytes: self.used.get(),
            reserved_bytes: chunks.iter().map(|c| c.buf.len()).sum(),
            chunk_count: chunks.len(),
            alloc_count: self.alloc_count.get(),
            peak_used_bytes: self.peak_used.get(),
        }
    }

    pub fn used_bytes(&self) -> usize {
        self.used.get()
    }

    pub fn reserved_bytes(&self) -> usize {
        self.stats().reserved_bytes
    }
}

impl Default for Arena {
    fn default() -> Self {
        Self::new(64 * 1024)
    }
}
