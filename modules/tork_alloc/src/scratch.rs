//! Per-frame scratch memory: rotating arenas for transient data.
//!
//! A [`FrameScratch`] owns `frame_count` arenas (2 by default:
//! double-buffered). [`FrameScratch::begin_frame`] advances to the
//! next arena and resets it, so data written during frame N stays
//! valid throughout frame N+1 (with 2 buffers) while frame N+2 reuses
//! the space. After warmup — once each arena's chunks cover the
//! per-frame working set — a frame performs **zero heap allocations**
//! through the scratch, which the tests verify by checking that
//! reserved bytes and chunk count stop changing.
//!
//! A thread-local instance is available via [`begin_frame`] /
//! [`with_scratch`] for systems that cannot thread a reference
//! through; explicit ownership is preferred where practical.

use crate::arena::Arena;
use std::cell::RefCell;

/// Rotating set of scratch arenas, one per in-flight frame.
pub struct FrameScratch {
    arenas: Vec<Arena>,
    current: usize,
    frame: u64,
}

impl FrameScratch {
    /// `frame_count` arenas (clamped to at least 1), each growing in
    /// `chunk_bytes` chunks. Use 2 for double-buffering, 3 when a
    /// render thread lags a frame behind simulation.
    pub fn new(frame_count: usize, chunk_bytes: usize) -> Self {
        let frame_count = frame_count.max(1);
        Self {
            arenas: (0..frame_count).map(|_| Arena::new(chunk_bytes)).collect(),
            current: 0,
            frame: 0,
        }
    }

    /// Double-buffered scratch with 256 KiB chunks.
    pub fn double_buffered() -> Self {
        Self::new(2, 256 * 1024)
    }

    /// Advance to the next frame's arena, resetting it, and return it.
    /// References into the previous frame's arena remain valid until
    /// that arena comes around again.
    pub fn begin_frame(&mut self) -> &Arena {
        self.current = (self.current + 1) % self.arenas.len();
        self.frame += 1;
        self.arenas[self.current].reset();
        &self.arenas[self.current]
    }

    /// The current frame's arena.
    pub fn arena(&self) -> &Arena {
        &self.arenas[self.current]
    }

    /// Frame counter, incremented by every `begin_frame`.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    pub fn frame_count(&self) -> usize {
        self.arenas.len()
    }

    /// Total bytes reserved across all frame arenas. Flat after
    /// warmup is the zero-heap-alloc-per-frame signal.
    pub fn total_reserved_bytes(&self) -> usize {
        self.arenas.iter().map(|a| a.reserved_bytes()).sum()
    }

    pub fn total_chunk_count(&self) -> usize {
        self.arenas.iter().map(|a| a.stats().chunk_count).sum()
    }

    /// Return all chunk memory to the heap (e.g. on level unload).
    pub fn release(&mut self) {
        for arena in &mut self.arenas {
            arena.release();
        }
    }
}

impl Default for FrameScratch {
    fn default() -> Self {
        Self::double_buffered()
    }
}

thread_local! {
    static SCRATCH: RefCell<FrameScratch> = RefCell::new(FrameScratch::double_buffered());
}

/// Advance this thread's scratch to the next frame. Call once per
/// frame per thread that uses [`with_scratch`].
pub fn begin_frame() {
    SCRATCH.with(|s| {
        s.borrow_mut().begin_frame();
    });
}

/// Run `f` with this thread's current frame arena. The arena
/// reference must not escape `f` (enforced by the closure signature);
/// copy out anything that must live longer, or use an owned
/// [`FrameScratch`] whose lifetimes you control.
pub fn with_scratch<R>(f: impl FnOnce(&Arena) -> R) -> R {
    SCRATCH.with(|s| {
        let scratch = s.borrow();
        f(scratch.arena())
    })
}

/// This thread's scratch frame counter.
pub fn frame() -> u64 {
    SCRATCH.with(|s| s.borrow().frame())
}
