//! GC / stack budget model for a reference-counted VM.
//!
//! Quirrel values on the heap (tables, arrays, classes, instances,
//! generators, threads, strings…) are reference-counted, with a
//! cycle collector for reference loops refcounting alone cannot
//! free. This accountant mirrors that shape host-side:
//!
//! - `alloc_object` / `release_object` track live refcounted
//!   objects and heap bytes against the sandbox ceiling.
//! - When allocations since the last collection cross the
//!   manifest `gc_threshold`, allocation returns
//!   `GcAdvice::CollectCycles` instead of silently growing —
//!   the host (later, the native bridge) runs the collector and
//!   reports what it freed via `collect_cycles`.
//! - Stack use is accounted in VM value slots: a call frame
//!   pushes slots, a suspended generator *keeps* its slots (and
//!   counts against the live-generator cap) until it finishes.
//!
//! Time is injected (`elapsed`) so tests and deterministic
//! replays stay exact; the native runtime will feed a real clock
//! through the same gate.

use crate::error::{Error, Result};
use crate::sandbox::SandboxLimits;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GcAdvice {
    /// Keep allocating; no collection due.
    None,
    /// Threshold crossed: run the cycle collector before the
    /// next allocation burst.
    CollectCycles,
}

#[derive(Debug, Clone)]
pub struct Budget {
    limits: SandboxLimits,
    gc_threshold: u64,
    fuel_used: u64,
    heap_bytes: u64,
    live_objects: u64,
    objects_since_gc: u64,
    gc_collections: u64,
    stack_slots_used: u32,
    depth: u32,
    live_generators: u32,
}

impl Budget {
    pub fn new(limits: SandboxLimits, gc_threshold: u64) -> Result<Self> {
        limits.validate()?;
        if gc_threshold == 0 {
            return Err(Error::Sandbox("gc_threshold must be non-zero".into()));
        }
        Ok(Self {
            limits,
            gc_threshold,
            fuel_used: 0,
            heap_bytes: 0,
            live_objects: 0,
            objects_since_gc: 0,
            gc_collections: 0,
            stack_slots_used: 0,
            depth: 0,
            live_generators: 0,
        })
    }

    pub fn consume_fuel(&mut self, amount: u64) -> Result<()> {
        let next = self
            .fuel_used
            .checked_add(amount)
            .ok_or_else(|| Error::Sandbox("fuel overflow".into()))?;
        if next > self.limits.fuel {
            return Err(Error::Sandbox(format!("fuel {next} > {}", self.limits.fuel)));
        }
        self.fuel_used = next;
        Ok(())
    }

    pub fn check_elapsed(&self, elapsed: Duration) -> Result<()> {
        if elapsed > self.limits.max_time {
            return Err(Error::Sandbox(format!("time {elapsed:?} > {:?}", self.limits.max_time)));
        }
        Ok(())
    }

    /// One refcounted heap object appears.
    pub fn alloc_object(&mut self, bytes: u64) -> Result<GcAdvice> {
        let next = self
            .heap_bytes
            .checked_add(bytes)
            .ok_or_else(|| Error::Sandbox("heap overflow".into()))?;
        if next > self.limits.max_heap_bytes {
            return Err(Error::Sandbox(format!(
                "heap {next} > {} bytes",
                self.limits.max_heap_bytes
            )));
        }
        self.heap_bytes = next;
        self.live_objects += 1;
        self.objects_since_gc += 1;
        Ok(if self.objects_since_gc >= self.gc_threshold {
            GcAdvice::CollectCycles
        } else {
            GcAdvice::None
        })
    }

    /// Refcount reached zero; the object is freed immediately.
    pub fn release_object(&mut self, bytes: u64) {
        self.heap_bytes = self.heap_bytes.saturating_sub(bytes);
        self.live_objects = self.live_objects.saturating_sub(1);
    }

    /// The cycle collector ran and freed unreachable loops.
    /// Returns how many objects it reclaimed.
    pub fn collect_cycles(&mut self, freed_objects: u64, freed_bytes: u64) -> u64 {
        let freed = freed_objects.min(self.live_objects);
        self.live_objects -= freed;
        self.heap_bytes = self.heap_bytes.saturating_sub(freed_bytes);
        self.objects_since_gc = 0;
        self.gc_collections += 1;
        freed
    }

    fn push_stack(&mut self, slots: u32) -> Result<()> {
        let next = self
            .stack_slots_used
            .checked_add(slots)
            .ok_or_else(|| Error::Sandbox("stack overflow".into()))?;
        if next > self.limits.max_stack_slots {
            return Err(Error::Sandbox(format!(
                "stack {next} slots > {}",
                self.limits.max_stack_slots
            )));
        }
        self.stack_slots_used = next;
        Ok(())
    }

    fn pop_stack(&mut self, slots: u32) {
        self.stack_slots_used = self.stack_slots_used.saturating_sub(slots);
    }

    /// Enter a call frame occupying `frame_slots` value slots.
    pub fn enter_call(&mut self, frame_slots: u32) -> Result<()> {
        if self.depth + 1 > self.limits.max_call_depth {
            return Err(Error::Sandbox(format!(
                "call depth {} > {}",
                self.depth + 1,
                self.limits.max_call_depth
            )));
        }
        self.push_stack(frame_slots)?;
        self.depth += 1;
        Ok(())
    }

    pub fn exit_call(&mut self, frame_slots: u32) {
        self.depth = self.depth.saturating_sub(1);
        self.pop_stack(frame_slots);
    }

    /// A generator/coroutine starts: its frame slots stay pinned
    /// while it is suspended between yields/resumes.
    pub fn open_generator(&mut self, frame_slots: u32) -> Result<()> {
        if self.live_generators + 1 > self.limits.max_live_generators {
            return Err(Error::Sandbox(format!(
                "live generators {} > {}",
                self.live_generators + 1,
                self.limits.max_live_generators
            )));
        }
        self.push_stack(frame_slots)?;
        self.live_generators += 1;
        Ok(())
    }

    /// Generator finished or was abandoned: slots and the live
    /// count are released together.
    pub fn close_generator(&mut self, frame_slots: u32) {
        self.live_generators = self.live_generators.saturating_sub(1);
        self.pop_stack(frame_slots);
    }

    pub fn fuel_used(&self) -> u64 {
        self.fuel_used
    }
    pub fn heap_bytes(&self) -> u64 {
        self.heap_bytes
    }
    pub fn live_objects(&self) -> u64 {
        self.live_objects
    }
    pub fn gc_collections(&self) -> u64 {
        self.gc_collections
    }
    pub fn stack_slots_used(&self) -> u32 {
        self.stack_slots_used
    }
    pub fn live_generators(&self) -> u32 {
        self.live_generators
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limits() -> SandboxLimits {
        SandboxLimits {
            fuel: 10,
            max_time: Duration::from_millis(5),
            max_heap_bytes: 100,
            max_stack_slots: 16,
            max_call_depth: 2,
            max_live_generators: 1,
            max_collection_entries: 10,
        }
    }

    #[test]
    fn fuel_time_heap_gates() {
        let mut b = Budget::new(limits(), 3).unwrap();
        b.consume_fuel(10).unwrap();
        assert!(b.consume_fuel(1).is_err());
        assert!(b.check_elapsed(Duration::from_millis(6)).is_err());
        assert_eq!(b.alloc_object(100).unwrap(), GcAdvice::None);
        assert!(b.alloc_object(1).is_err()); // heap ceiling
        b.release_object(60);
        assert_eq!(b.heap_bytes(), 40);
        assert_eq!(b.live_objects(), 0);
    }

    #[test]
    fn gc_threshold_and_collection() {
        let mut b = Budget::new(limits(), 3).unwrap();
        assert_eq!(b.alloc_object(10).unwrap(), GcAdvice::None);
        assert_eq!(b.alloc_object(10).unwrap(), GcAdvice::None);
        assert_eq!(b.alloc_object(10).unwrap(), GcAdvice::CollectCycles);
        // Collector frees a 2-object reference cycle.
        assert_eq!(b.collect_cycles(2, 20), 2);
        assert_eq!(b.live_objects(), 1);
        assert_eq!(b.gc_collections(), 1);
        // Counter reset: next allocation does not immediately re-advise.
        assert_eq!(b.alloc_object(10).unwrap(), GcAdvice::None);
        assert!(Budget::new(limits(), 0).is_err());
    }

    #[test]
    fn stack_depth_and_generator_pinning() {
        let mut b = Budget::new(limits(), 100).unwrap();
        b.enter_call(8).unwrap();
        b.enter_call(8).unwrap();
        assert!(b.enter_call(1).is_err()); // depth cap (2)
        b.exit_call(8);
        // Suspended generator pins its slots against the same stack.
        b.open_generator(8).unwrap();
        assert_eq!(b.stack_slots_used(), 16);
        assert!(b.open_generator(1).is_err()); // live-generator cap (1)
        b.close_generator(8);
        assert_eq!(b.live_generators(), 0);
        b.exit_call(8);
        assert_eq!(b.stack_slots_used(), 0);
    }
}
