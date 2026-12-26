//! Budgeted, prioritised background pre-warming.
//!
//! The queue is drained a slice at a time — typically once per frame
//! during loading screens or idle moments — under two budgets: a maximum
//! number of items and a maximum estimated compile time. Both are hard
//! limits: an item whose estimated cost exceeds the remaining time
//! budget is deferred, never started, so a frame is never blown by an
//! optimistic estimate. The caller compiles each returned descriptor
//! (or lets [`PrewarmQueue::process`] drive the cache directly).

use crate::cache::PsoCache;
use crate::descriptor::{PsoDescriptor, PsoKey};
use crate::error::Result;
use std::collections::HashSet;

/// Pre-warm priority. Higher priority drains first; within one priority,
/// first-in-first-out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Priority {
    Low = 0,
    Normal = 1,
    High = 2,
    Critical = 3,
}

/// Per-call budget for [`PrewarmQueue::process`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PrewarmBudget {
    pub max_items: usize,
    /// Maximum total *estimated* compile time, in milliseconds.
    pub max_estimated_ms: f32,
}

impl PrewarmBudget {
    /// A typical per-frame slice: a few pipelines, ~2 ms of estimates.
    pub fn per_frame() -> Self {
        Self { max_items: 4, max_estimated_ms: 2.0 }
    }
    /// Loading-screen slice: no item cap, generous time.
    pub fn loading(max_estimated_ms: f32) -> Self {
        Self { max_items: usize::MAX, max_estimated_ms }
    }
}

/// What one `process` call did.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PrewarmReport {
    /// Keys compiled (inserted into the cache) this call, in order.
    pub compiled: Vec<PsoKey>,
    /// Sum of estimated costs of `compiled`.
    pub estimated_ms_spent: f32,
    /// Items still queued afterwards.
    pub remaining: usize,
    /// Items skipped because their estimate alone exceeds the whole
    /// time budget — they will never drain until the budget grows.
    pub oversized_deferred: usize,
    /// Queued items dropped because they were already in the cache.
    pub already_cached: usize,
}

struct Queued {
    descriptor: PsoDescriptor,
    priority: Priority,
    estimated_ms: f32,
    seq: u64,
}

/// Prioritised pre-warm queue with deduplication.
#[derive(Default)]
pub struct PrewarmQueue {
    items: Vec<Queued>,
    queued_keys: HashSet<PsoKey>,
    next_seq: u64,
    pub total_enqueued: u64,
    pub total_compiled: u64,
}

impl PrewarmQueue {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    /// Total estimated milliseconds of everything queued.
    pub fn estimated_ms_remaining(&self) -> f32 {
        self.items.iter().map(|i| i.estimated_ms).sum()
    }

    /// Queue a descriptor for pre-warming. Returns `false` (and queues
    /// nothing) if the same pipeline is already queued; re-queueing at a
    /// higher priority upgrades the existing entry instead.
    pub fn enqueue(&mut self, desc: PsoDescriptor, priority: Priority) -> Result<bool> {
        self.enqueue_with_estimate(desc, priority, None)
    }

    /// As [`Self::enqueue`], with a caller-measured compile cost.
    pub fn enqueue_with_estimate(
        &mut self,
        desc: PsoDescriptor,
        priority: Priority,
        estimated_ms: Option<f32>,
    ) -> Result<bool> {
        desc.validate()?;
        let key = desc.key();
        if self.queued_keys.contains(&key) {
            if let Some(item) = self.items.iter_mut().find(|i| i.descriptor.key() == key) {
                if priority > item.priority {
                    item.priority = priority;
                }
            }
            return Ok(false);
        }
        let estimated_ms = estimated_ms
            .unwrap_or_else(|| desc.estimated_compile_ms())
            .max(0.0);
        self.items.push(Queued {
            descriptor: desc,
            priority,
            estimated_ms,
            seq: self.next_seq,
        });
        self.next_seq += 1;
        self.queued_keys.insert(key);
        self.total_enqueued += 1;
        Ok(true)
    }

    /// Drain the queue into `cache` under `budget`, highest priority
    /// first. `compile` is invoked for each descriptor actually
    /// compiled (the real GPU pipeline creation); if it fails, that item
    /// is dropped from the queue, counted nowhere as compiled, and
    /// processing continues with the next item — one bad shader must not
    /// stall pre-warming of everything else. The error is returned in
    /// the report's place only via `on_error`.
    pub fn process<E>(
        &mut self,
        cache: &mut PsoCache,
        budget: PrewarmBudget,
        mut compile: impl FnMut(&PsoDescriptor) -> std::result::Result<(), E>,
        mut on_error: impl FnMut(&PsoDescriptor, E),
    ) -> PrewarmReport {
        // Highest priority first, FIFO within a priority.
        self.items
            .sort_by(|a, b| b.priority.cmp(&a.priority).then(a.seq.cmp(&b.seq)));
        let mut report = PrewarmReport::default();
        let mut kept: Vec<Queued> = Vec::new();
        for item in std::mem::take(&mut self.items) {
            let key = item.descriptor.key();
            if cache.contains(&item.descriptor) {
                self.queued_keys.remove(&key);
                report.already_cached += 1;
                continue;
            }
            let fits_items = report.compiled.len() < budget.max_items;
            let fits_time =
                report.estimated_ms_spent + item.estimated_ms <= budget.max_estimated_ms;
            if !fits_items || !fits_time {
                if item.estimated_ms > budget.max_estimated_ms {
                    report.oversized_deferred += 1;
                }
                kept.push(item);
                continue;
            }
            match compile(&item.descriptor) {
                Ok(()) => {
                    // Validated at enqueue; insert cannot fail on
                    // validation, but stay total if it ever does.
                    let _ = cache.insert(item.descriptor.clone());
                    report.estimated_ms_spent += item.estimated_ms;
                    report.compiled.push(key);
                    self.total_compiled += 1;
                }
                Err(e) => on_error(&item.descriptor, e),
            }
            self.queued_keys.remove(&key);
        }
        self.items = kept;
        report.remaining = self.items.len();
        report
    }

    /// Drop everything queued (e.g. level unload).
    pub fn clear(&mut self) {
        self.items.clear();
        self.queued_keys.clear();
    }
}
