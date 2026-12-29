//! Upload sinks: where a plan's copies go.
//!
//! Two sinks ship here. [`queue_plan_to_bridge`] packs the plan
//! into a `tork_bridge` command buffer as one
//! `BufferUploadBatch` — the path a RenderingDevice consumer
//! drains in its single per-frame bridge submit, applying each
//! record with `buffer_update`. [`CpuSink`] applies plans to
//! plain byte buffers, one per slot: the verification/readback
//! sink tests (and headless tools) use to prove slot contents
//! match staging byte for byte. No GPU dispatch happens in this
//! crate; claiming otherwise would be dishonest.

use crate::mirror::{BufferedMirror, UploadPlan};
use tork_bridge::{BridgeError, CommandBuffer};

/// Queue a plan's copies into the bridge as one upload batch.
/// With `try_only`, refuses (queueing nothing) when the batch
/// would exceed the bridge's preallocated upload arenas — the
/// zero-allocation frame path. An empty plan queues nothing and
/// succeeds.
pub fn queue_plan_to_bridge(
    mirror: &BufferedMirror,
    plan: &UploadPlan,
    buffer: &mut CommandBuffer,
    try_only: bool,
) -> Result<(), BridgeError> {
    if plan.copies.is_empty() {
        return Ok(());
    }
    let staging = mirror.staging_bytes();
    let copies: Vec<(u32, &[u8])> = plan
        .copies
        .iter()
        .map(|c| (c.dst_offset as u32, &staging[c.src.clone()]))
        .collect();
    if try_only {
        buffer.try_push_upload_batch(plan.buffer_id, &copies)
    } else {
        buffer.push_upload_batch(plan.buffer_id, &copies)
    }
}

/// CPU verification sink: one byte buffer per slot, applied
/// exactly as a GPU consumer would (realloc to capacity, then
/// copy ranges). `verify` proves a slot's live range equals
/// staging — the readback assertion for mirror correctness.
#[derive(Debug)]
pub struct CpuSink {
    buffers: Vec<Vec<u8>>,
    element_counts: Vec<usize>,
    stride: usize,
}

impl CpuSink {
    pub fn new(slot_count: usize, stride: usize) -> Self {
        CpuSink {
            buffers: vec![Vec::new(); slot_count],
            element_counts: vec![0; slot_count],
            stride,
        }
    }

    pub fn apply(&mut self, mirror: &BufferedMirror, plan: &UploadPlan) {
        let buf = &mut self.buffers[plan.slot];
        if plan.realloc {
            buf.clear();
            buf.resize(plan.capacity_elements * self.stride, 0);
        }
        let staging = mirror.staging_bytes();
        for copy in &plan.copies {
            buf[copy.dst_offset..copy.dst_offset + copy.len()]
                .copy_from_slice(&staging[copy.src.clone()]);
        }
        self.element_counts[plan.slot] = plan.element_count;
    }

    pub fn buffer(&self, slot: usize) -> &[u8] {
        &self.buffers[slot]
    }

    pub fn element_count(&self, slot: usize) -> usize {
        self.element_counts[slot]
    }

    /// Live range of `slot` equals the mirror's staging bytes.
    pub fn verify(&self, mirror: &BufferedMirror, slot: usize) -> bool {
        let live = mirror.staging_bytes();
        self.element_counts[slot] == mirror.len()
            && self.buffers[slot].len() >= live.len()
            && self.buffers[slot][..live.len()] == *live
    }
}
