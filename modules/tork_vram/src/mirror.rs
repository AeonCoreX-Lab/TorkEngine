//! The BufferedVRAM mirror itself: CPU staging + a ring of GPU
//! buffer slots, each with its own dirty-range set.
//!
//! Why per-slot dirty sets: with double/triple buffering the GPU
//! reads slot *k* while the CPU prepares slot *k+1*, and each
//! slot's contents lag the staging buffer by a different amount.
//! A change therefore marks the range dirty in **every** slot;
//! each frame uploads only the ranges dirty for the slot being
//! written and clears exactly those. A slot that was skipped for
//! several frames (budget deferral, fence stall) automatically
//! accumulates everything it missed — no full re-upload unless
//! the buffer grew, which is reported as `realloc` in the plan.
//!
//! Frame flow:
//! 1. Mutate staging (`write_*`, `push_*`, `swap_remove`, or an
//!    ECS sync). Unchanged writes are detected by byte comparison
//!    and dirty nothing.
//! 2. `plan_upload(budget)` — pure: computes the copy list for
//!    the next slot without mutating dirty state. Fails with
//!    [`VramError::SlotBusy`] if that slot's fence has not
//!    completed; the mirror never overwrites a buffer the GPU
//!    may still be reading.
//! 3. Hand the plan to a sink (bridge batch, RenderingDevice
//!    `buffer_update`, CPU verification buffer).
//! 4. `commit_plan(&plan)` — clears the uploaded ranges for that
//!    slot, stamps its fence with the frame number, rotates.
//!    If the sink failed, skip the commit: dirty ranges remain
//!    and the next plan retries them.
//! 5. `complete_fence(f)` as GPU fences retire.

use crate::dirty::{ByteRange, DirtyRanges};
use crate::error::VramError;
use crate::layout::{BufferLayout, GpuElement};
use std::ops::Range;

/// How many GPU buffer slots rotate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Buffering {
    /// Two slots: CPU writes one while GPU reads the other.
    /// A slow GPU frame stalls the next plan (`SlotBusy`).
    Double,
    /// Three slots: one extra frame of slack before stalling,
    /// at 1.5x the VRAM of double buffering.
    Triple,
}

impl Buffering {
    pub fn slots(self) -> usize {
        match self {
            Buffering::Double => 2,
            Buffering::Triple => 3,
        }
    }
}

/// Mirror construction parameters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MirrorConfig {
    pub layout: BufferLayout,
    pub buffering: Buffering,
    /// Caller-assigned GPU buffer identity, carried into upload
    /// plans and bridge batches.
    pub buffer_id: u32,
}

impl MirrorConfig {
    pub fn new(layout: BufferLayout, buffering: Buffering, buffer_id: u32) -> Self {
        MirrorConfig {
            layout,
            buffering,
            buffer_id,
        }
    }
}

/// One copy in an upload plan: staging bytes `src` go to the GPU
/// buffer at `dst_offset`. `src.start == dst_offset` always (the
/// mirror is a 1:1 image); both are carried so sinks never have
/// to assume it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UploadCopy {
    pub dst_offset: usize,
    pub src: Range<usize>,
}

impl UploadCopy {
    pub fn len(&self) -> usize {
        self.src.end - self.src.start
    }
    pub fn is_empty(&self) -> bool {
        self.src.is_empty()
    }
}

/// A frame's upload work for one slot. Produced by
/// [`BufferedMirror::plan_upload`]; valid until staging is
/// mutated or the plan is committed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UploadPlan {
    pub frame: u64,
    /// Fence value stamped on the slot at commit (`frame + 1`, so
    /// fence 0 always means "nothing completed"). Pass this to
    /// `complete_fence` when the GPU finishes the frame.
    pub fence: u64,
    pub slot: usize,
    pub buffer_id: u32,
    /// Live elements the consumer should draw/use this frame.
    pub element_count: usize,
    /// Slot capacity in elements after this plan. When `realloc`
    /// is set the consumer must (re)allocate the slot's GPU
    /// buffer at this capacity before applying copies.
    pub capacity_elements: usize,
    pub realloc: bool,
    pub copies: Vec<UploadCopy>,
    pub upload_bytes: usize,
    /// Dirty bytes left for a later frame by the budget.
    pub deferred_bytes: usize,
    /// The plan uploads the entire live range.
    pub full_upload: bool,
}

impl UploadPlan {
    pub fn is_empty(&self) -> bool {
        self.copies.is_empty() && !self.realloc
    }
}

/// Cumulative mirror counters, for frame-time/upload budgeting
/// and honest reporting (measured bytes, never estimates).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MirrorStats {
    pub frames_committed: u64,
    pub uploaded_bytes: u64,
    pub upload_copies: u64,
    pub deferred_bytes: u64,
    pub reallocs: u64,
    pub full_uploads: u64,
    pub slot_busy_rejections: u64,
}

struct SlotState {
    dirty: DirtyRanges,
    /// Capacity this slot's GPU buffer was last allocated at;
    /// 0 = never allocated.
    allocated_capacity: usize,
    in_flight_fence: Option<u64>,
}

pub struct BufferedMirror {
    config: MirrorConfig,
    staging: Vec<u8>,
    len: usize,
    capacity: usize,
    slots: Vec<SlotState>,
    next_slot: usize,
    frame: u64,
    completed_fence: u64,
    stats: MirrorStats,
}

impl BufferedMirror {
    pub fn new(config: MirrorConfig) -> Result<Self, VramError> {
        config.layout.validate()?;
        let capacity = config.layout.initial_capacity;
        let bytes = config.layout.byte_len(capacity)?;
        Ok(BufferedMirror {
            slots: (0..config.buffering.slots())
                .map(|_| SlotState {
                    dirty: DirtyRanges::new(config.layout.merge_gap_bytes),
                    allocated_capacity: 0,
                    in_flight_fence: None,
                })
                .collect(),
            staging: vec![0u8; bytes],
            len: 0,
            capacity,
            next_slot: 0,
            frame: 0,
            completed_fence: 0,
            stats: MirrorStats::default(),
            config,
        })
    }

    pub fn config(&self) -> MirrorConfig {
        self.config
    }
    pub fn stride(&self) -> usize {
        self.config.layout.stride
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn capacity(&self) -> usize {
        self.capacity
    }
    pub fn slot_count(&self) -> usize {
        self.slots.len()
    }
    pub fn next_slot(&self) -> usize {
        self.next_slot
    }
    pub fn frame(&self) -> u64 {
        self.frame
    }
    pub fn stats(&self) -> MirrorStats {
        self.stats
    }

    /// Live staging bytes (`len * stride`).
    pub fn staging_bytes(&self) -> &[u8] {
        &self.staging[..self.len * self.stride()]
    }

    pub fn element_bytes(&self, index: usize) -> Option<&[u8]> {
        if index >= self.len {
            return None;
        }
        let s = self.stride();
        Some(&self.staging[index * s..(index + 1) * s])
    }

    /// Dirty bytes pending for a slot.
    pub fn dirty_bytes(&self, slot: usize) -> usize {
        self.slots
            .get(slot)
            .map(|s| s.dirty.total_bytes())
            .unwrap_or(0)
    }

    /// Dirty bytes the next plan would upload (before budget).
    pub fn pending_dirty_bytes(&self) -> usize {
        self.dirty_bytes(self.next_slot)
    }

    fn mark_dirty(&mut self, start: usize, end: usize) {
        for slot in &mut self.slots {
            slot.dirty.insert(start, end);
        }
    }

    fn mark_element_dirty(&mut self, index: usize) {
        let s = self.stride();
        self.mark_dirty(index * s, (index + 1) * s);
    }

    /// Mark the whole live range dirty in every slot. For
    /// callers that mutated staging through a raw pointer or
    /// know the GPU contents were invalidated (device loss,
    /// buffer recreation).
    pub fn mark_all_dirty(&mut self) {
        let end = self.len * self.stride();
        self.mark_dirty(0, end);
    }

    /// Grow capacity to hold at least `count` elements. Growth
    /// marks the live range dirty in every slot and makes each
    /// slot's next plan carry `realloc`. Returns whether it grew.
    pub fn reserve(&mut self, count: usize) -> Result<bool, VramError> {
        let want = self.config.layout.capacity_for(count, self.capacity)?;
        if want == self.capacity {
            return Ok(false);
        }
        let bytes = self.config.layout.byte_len(want)?;
        self.staging.resize(bytes, 0);
        self.capacity = want;
        self.mark_all_dirty();
        Ok(true)
    }

    fn check_element(&self, bytes: &[u8]) -> Result<(), VramError> {
        if bytes.len() != self.stride() {
            return Err(VramError::ElementSizeMismatch {
                expected: self.stride(),
                actual: bytes.len(),
            });
        }
        Ok(())
    }

    /// Append one element; returns its index. Grows if needed.
    pub fn push_bytes(&mut self, bytes: &[u8]) -> Result<usize, VramError> {
        self.check_element(bytes)?;
        self.reserve(self.len + 1)?;
        let index = self.len;
        let s = self.stride();
        self.staging[index * s..(index + 1) * s].copy_from_slice(bytes);
        self.len += 1;
        self.mark_element_dirty(index);
        Ok(index)
    }

    pub fn push_element<T: GpuElement>(&mut self, value: &T) -> Result<usize, VramError> {
        if T::STRIDE != self.stride() {
            return Err(VramError::ElementSizeMismatch {
                expected: self.stride(),
                actual: T::STRIDE,
            });
        }
        let mut scratch = vec![0u8; T::STRIDE];
        value.encode(&mut scratch);
        self.push_bytes(&scratch)
    }

    /// Write one element. Returns `true` if the bytes changed
    /// (and the range was dirtied in every slot); identical
    /// writes dirty nothing — the common case for mostly-static
    /// instance data.
    pub fn write_bytes(&mut self, index: usize, bytes: &[u8]) -> Result<bool, VramError> {
        self.check_element(bytes)?;
        if index >= self.len {
            return Err(VramError::IndexOutOfBounds {
                index,
                len: self.len,
            });
        }
        let s = self.stride();
        let dst = &mut self.staging[index * s..(index + 1) * s];
        if dst == bytes {
            return Ok(false);
        }
        dst.copy_from_slice(bytes);
        self.mark_element_dirty(index);
        Ok(true)
    }

    pub fn write_element<T: GpuElement>(
        &mut self,
        index: usize,
        value: &T,
    ) -> Result<bool, VramError> {
        if T::STRIDE != self.stride() {
            return Err(VramError::ElementSizeMismatch {
                expected: self.stride(),
                actual: T::STRIDE,
            });
        }
        let mut scratch = vec![0u8; T::STRIDE];
        value.encode(&mut scratch);
        self.write_bytes(index, &scratch)
    }

    /// Write a run of whole elements starting at `start`.
    /// Returns how many elements actually changed; only changed
    /// runs are dirtied.
    pub fn write_range_bytes(&mut self, start: usize, bytes: &[u8]) -> Result<usize, VramError> {
        let s = self.stride();
        if bytes.len() % s != 0 {
            return Err(VramError::ElementSizeMismatch {
                expected: s,
                actual: bytes.len() % s,
            });
        }
        let count = bytes.len() / s;
        if start + count > self.len {
            return Err(VramError::IndexOutOfBounds {
                index: start + count,
                len: self.len,
            });
        }
        let mut changed = 0;
        let mut run_start: Option<usize> = None;
        for i in 0..count {
            let idx = start + i;
            let src = &bytes[i * s..(i + 1) * s];
            if self.staging[idx * s..(idx + 1) * s] != *src {
                self.staging[idx * s..(idx + 1) * s].copy_from_slice(src);
                changed += 1;
                if run_start.is_none() {
                    run_start = Some(idx);
                }
            } else if let Some(rs) = run_start.take() {
                self.mark_dirty(rs * s, idx * s);
            }
        }
        if let Some(rs) = run_start {
            self.mark_dirty(rs * s, (start + count) * s);
        }
        Ok(changed)
    }

    /// Remove an element by moving the last element into its
    /// place (dense instance-buffer semantics). The moved
    /// element's new slot is dirtied; the caller fixes up any
    /// entity→slot mapping for the moved element. Returns
    /// whether an element moved.
    pub fn swap_remove(&mut self, index: usize) -> Result<bool, VramError> {
        if index >= self.len {
            return Err(VramError::IndexOutOfBounds {
                index,
                len: self.len,
            });
        }
        let last = self.len - 1;
        let moved = index != last;
        if moved {
            let s = self.stride();
            self.staging
                .copy_within(last * s..(last + 1) * s, index * s);
        }
        self.len -= 1;
        let live_end = self.len * self.stride();
        for slot in &mut self.slots {
            slot.dirty.clip(live_end);
        }
        if moved {
            self.mark_element_dirty(index);
        }
        Ok(moved)
    }

    /// Shrink the live range. Capacity (and GPU allocations)
    /// stay; the plan's `element_count` tells the consumer the
    /// new live count.
    pub fn truncate(&mut self, len: usize) {
        if len < self.len {
            self.len = len;
            let live_end = self.len * self.stride();
            for slot in &mut self.slots {
                slot.dirty.clip(live_end);
            }
        }
    }

    pub fn clear(&mut self) {
        self.truncate(0);
    }

    /// Compute the upload plan for the next slot. Pure with
    /// respect to dirty state: nothing is cleared until
    /// [`BufferedMirror::commit_plan`].
    ///
    /// `budget` caps uploaded bytes this frame (split at element
    /// boundaries); the remainder stays dirty and is reported as
    /// `deferred_bytes`. `None` uploads everything pending.
    pub fn plan_upload(&mut self, budget: Option<usize>) -> Result<UploadPlan, VramError> {
        let slot_index = self.next_slot;
        let slot = &self.slots[slot_index];
        if let Some(fence) = slot.in_flight_fence {
            if fence > self.completed_fence {
                self.stats.slot_busy_rejections += 1;
                return Err(VramError::SlotBusy {
                    slot: slot_index,
                    fence,
                    completed_fence: self.completed_fence,
                });
            }
        }
        let stride = self.stride();
        let total_dirty = slot.dirty.total_bytes();
        if let Some(b) = budget {
            if b < stride && total_dirty > 0 {
                return Err(VramError::BudgetTooSmall { budget: b, stride });
            }
        }
        let mut copies: Vec<UploadCopy> = Vec::new();
        let mut upload_bytes = 0usize;
        let mut remaining_budget = budget.unwrap_or(usize::MAX);
        for range in slot.dirty.ranges() {
            if remaining_budget == 0 {
                break;
            }
            // Split at an element boundary so a deferred tail
            // never tears an element across frames.
            let take = range.len().min(remaining_budget);
            let take = (take / stride) * stride;
            if take == 0 {
                break;
            }
            copies.push(UploadCopy {
                dst_offset: range.start,
                src: range.start..range.start + take,
            });
            upload_bytes += take;
            remaining_budget -= take;
        }
        let live_bytes = self.len * stride;
        Ok(UploadPlan {
            frame: self.frame,
            fence: self.frame + 1,
            slot: slot_index,
            buffer_id: self.config.buffer_id,
            element_count: self.len,
            capacity_elements: self.capacity,
            realloc: slot.allocated_capacity != self.capacity,
            copies,
            upload_bytes,
            deferred_bytes: total_dirty - upload_bytes,
            full_upload: live_bytes > 0 && upload_bytes >= live_bytes,
        })
    }

    /// Commit a plan after its copies were handed to the GPU:
    /// clear exactly the uploaded ranges for that slot, stamp
    /// the slot's fence, and rotate to the next slot.
    pub fn commit_plan(&mut self, plan: &UploadPlan) -> Result<(), VramError> {
        if plan.frame != self.frame || plan.slot != self.next_slot {
            return Err(VramError::StalePlan {
                plan_frame: plan.frame,
                current_frame: self.frame,
            });
        }
        let removed: Vec<ByteRange> = plan
            .copies
            .iter()
            .map(|c| ByteRange::new(c.src.start, c.src.end))
            .collect();
        let slot = &mut self.slots[plan.slot];
        slot.dirty.subtract(&removed);
        slot.allocated_capacity = plan.capacity_elements;
        slot.in_flight_fence = Some(plan.fence);
        self.stats.frames_committed += 1;
        self.stats.uploaded_bytes += plan.upload_bytes as u64;
        self.stats.upload_copies += plan.copies.len() as u64;
        self.stats.deferred_bytes += plan.deferred_bytes as u64;
        if plan.realloc {
            self.stats.reallocs += 1;
        }
        if plan.full_upload {
            self.stats.full_uploads += 1;
        }
        self.next_slot = (self.next_slot + 1) % self.slots.len();
        self.frame += 1;
        Ok(())
    }

    /// Record that GPU work up to `fence` has completed, freeing
    /// slots stamped at or below it for reuse.
    pub fn complete_fence(&mut self, fence: u64) {
        self.completed_fence = self.completed_fence.max(fence);
        for slot in &mut self.slots {
            if let Some(f) = slot.in_flight_fence {
                if f <= self.completed_fence {
                    slot.in_flight_fence = None;
                }
            }
        }
    }

    /// Complete every outstanding fence (device idle / shutdown /
    /// CPU-only sinks that apply plans synchronously).
    pub fn complete_all(&mut self) {
        self.complete_fence(u64::MAX);
    }

    pub fn completed_fence(&self) -> u64 {
        self.completed_fence
    }

    /// Whether a slot is still marked in flight.
    pub fn slot_in_flight(&self, slot: usize) -> bool {
        self.slots
            .get(slot)
            .map(|s| s.in_flight_fence.is_some())
            .unwrap_or(false)
    }
}
