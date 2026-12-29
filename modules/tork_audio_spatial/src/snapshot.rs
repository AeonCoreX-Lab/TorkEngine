//! Lock-free snapshot publication for spatial audio
//! (roadmap: lock-free snapshot spatial audio).
//!
//! The game thread publishes an immutable [`AudioSnapshot`]
//! (listener + every emitter) and the audio thread reads the
//! latest one. Neither side ever blocks the other and the audio
//! thread can never observe a torn half-updated scene:
//!
//! - Three slots rotate through *writing / published / reading*
//!   roles. The writer only ever writes a slot that is neither
//!   published nor being read; the reader only ever reads the
//!   published slot and pins it for the duration of its guard.
//! - Role changes are single atomic CAS operations on one state
//!   byte — no mutex anywhere, no allocation after the slots'
//!   source vectors have grown to scene size (capacity is kept).
//! - Contract: **one writer thread, one reader thread** (the
//!   game/audio pair this exists for). A second concurrent
//!   reader guard is refused (`None`) rather than racing.
//!
//! Applies to the pure-Rust fallback; the Steam Audio path keeps
//! its own threading contract, opt-in and never default.

use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicU8, Ordering};

use crate::batch::spatialize_batch;
use crate::model::{Listener, Source, SpatialGain};

/// Immutable scene state for one audio block.
#[derive(Clone, Debug)]
pub struct AudioSnapshot {
    /// Monotonic publication counter (1 for the first publish).
    pub sequence: u64,
    pub listener: Listener,
    pub sources: Vec<Source>,
}

impl Default for AudioSnapshot {
    fn default() -> Self {
        Self {
            sequence: 0,
            listener: Listener::default(),
            sources: Vec::new(),
        }
    }
}

// State byte layout: bits 0..2 published slot, bits 2..4 reading
// slot (3 = nobody reading). The writing slot is derived: the
// one slot that is neither published nor reading.
const NO_READER: u8 = 3;

fn pack(published: u8, reading: u8) -> u8 {
    published | (reading << 2)
}
fn published_of(state: u8) -> u8 {
    state & 0b11
}
fn reading_of(state: u8) -> u8 {
    (state >> 2) & 0b11
}
fn free_slot(published: u8, reading: u8) -> u8 {
    (0..3)
        .find(|&s| s != published && s != reading)
        .expect("one of three slots is always free")
}

/// Triple-buffered snapshot channel. Share between the game and
/// audio threads with `Arc`.
pub struct SnapshotChannel {
    slots: [UnsafeCell<AudioSnapshot>; 3],
    state: AtomicU8,
    next_sequence: std::sync::atomic::AtomicU64,
}

// SAFETY: slot access is arbitrated by `state` — the writer
// mutates only the free slot, the reader reads only its pinned
// slot, and published/reading/free are always three distinct
// roles, so no slot is ever aliased mutably. Publication uses
// Release CAS and acquisition Acquire CAS, ordering the slot
// contents before the role change that exposes them.
unsafe impl Send for SnapshotChannel {}
unsafe impl Sync for SnapshotChannel {}

impl Default for SnapshotChannel {
    fn default() -> Self {
        Self::new()
    }
}

impl SnapshotChannel {
    pub fn new() -> Self {
        Self {
            slots: [
                UnsafeCell::new(AudioSnapshot::default()),
                UnsafeCell::new(AudioSnapshot::default()),
                UnsafeCell::new(AudioSnapshot::default()),
            ],
            state: AtomicU8::new(pack(0, NO_READER)),
            next_sequence: std::sync::atomic::AtomicU64::new(1),
        }
    }

    /// Publish a new snapshot (game thread). Never blocks, never
    /// waits for the reader; reuses slot capacity so steady-state
    /// publishing does not allocate. Returns the sequence number.
    pub fn publish(&self, listener: Listener, sources: &[Source]) -> u64 {
        let sequence = self.next_sequence.fetch_add(1, Ordering::Relaxed);
        loop {
            let state = self.state.load(Ordering::Acquire);
            let slot = free_slot(published_of(state), reading_of(state));
            // SAFETY: `slot` is neither published nor reading in
            // `state`. The reader can only pin the *published*
            // slot, so it cannot start reading `slot` while we
            // write; if the state changed under us, the CAS below
            // fails and we retry — but could the reader have
            // pinned `slot` in between? Only if `slot` became
            // published, which only this writer does, and this
            // writer is single. So the write is unaliased.
            let snap = unsafe { &mut *self.slots[slot as usize].get() };
            snap.sequence = sequence;
            snap.listener = listener;
            snap.sources.clear();
            snap.sources.extend_from_slice(sources);
            // Publish: swap published role to `slot`, preserving
            // the reader pin exactly as observed.
            match self.state.compare_exchange(
                state,
                pack(slot, reading_of(state)),
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return sequence,
                Err(_) => continue,
            }
        }
    }

    /// Pin the latest published snapshot (audio thread). The
    /// guard derefs to the snapshot; dropping it releases the
    /// pin. Returns `None` if another guard is still alive
    /// (single-reader contract) — the caller keeps its previous
    /// block rather than blocking.
    pub fn acquire(&self) -> Option<SnapshotGuard<'_>> {
        loop {
            let state = self.state.load(Ordering::Acquire);
            if reading_of(state) != NO_READER {
                return None;
            }
            let slot = published_of(state);
            match self.state.compare_exchange(
                state,
                pack(slot, slot),
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => {
                    return Some(SnapshotGuard {
                        channel: self,
                        slot,
                    })
                }
                Err(_) => continue,
            }
        }
    }

    /// Sequence of the currently published snapshot (0 = none
    /// published yet). Diagnostic; the audio path uses guards.
    pub fn published_sequence(&self) -> u64 {
        match self.acquire() {
            Some(guard) => guard.sequence,
            None => 0,
        }
    }
}

/// Pinned read access to one snapshot. While alive, the writer
/// publishes into other slots and this view cannot change.
pub struct SnapshotGuard<'a> {
    channel: &'a SnapshotChannel,
    slot: u8,
}

impl std::ops::Deref for SnapshotGuard<'_> {
    type Target = AudioSnapshot;
    fn deref(&self) -> &AudioSnapshot {
        // SAFETY: this slot is pinned as `reading`, so the writer
        // never selects it as its free slot.
        unsafe { &*self.channel.slots[self.slot as usize].get() }
    }
}

impl Drop for SnapshotGuard<'_> {
    fn drop(&mut self) {
        loop {
            let state = self.channel.state.load(Ordering::Acquire);
            debug_assert_eq!(reading_of(state), self.slot);
            match self.channel.state.compare_exchange(
                state,
                pack(published_of(state), NO_READER),
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => break,
                Err(_) => continue,
            }
        }
    }
}

/// Spatialize every source in a snapshot into `out` (the audio
/// thread's per-block call). Returns entries written.
pub fn spatialize_snapshot(snapshot: &AudioSnapshot, out: &mut [SpatialGain]) -> usize {
    spatialize_batch(&snapshot.sources, &snapshot.listener, out)
}
