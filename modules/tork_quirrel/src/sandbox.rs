//! Sandbox limits for one Quirrel VM / script invocation.
//!
//! Zero means the dimension is not permitted at all, not
//! "unlimited" — unlimited must be spelled `u64::MAX` by the host,
//! deliberately. Stack is measured in VM value slots (the unit
//! the VM stack is created in), and live generators/coroutines
//! are capped separately because each one pins its stack frame
//! and captured values while suspended.

use crate::error::{Error, Result};
use crate::manifest::ScriptManifest;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SandboxLimits {
    /// Instruction (fuel) budget for one script call/resume.
    pub fuel: u64,
    /// Wall-clock budget for one script call/resume.
    pub max_time: Duration,
    /// Refcounted heap bytes a script may hold at once.
    pub max_heap_bytes: u64,
    /// VM value-stack slots (must cover the manifest request).
    pub max_stack_slots: u32,
    pub max_call_depth: u32,
    /// Suspended generators + coroutine threads alive at once.
    pub max_live_generators: u32,
    /// Entries in any single table/array a script builds.
    pub max_collection_entries: u64,
}

impl Default for SandboxLimits {
    fn default() -> Self {
        Self {
            fuel: 1_000_000,
            max_time: Duration::from_millis(8),
            max_heap_bytes: 16 * 1024 * 1024,
            max_stack_slots: 1024,
            max_call_depth: 64,
            max_live_generators: 256,
            max_collection_entries: 100_000,
        }
    }
}

impl SandboxLimits {
    pub fn validate(&self) -> Result<()> {
        if self.fuel == 0
            || self.max_time.is_zero()
            || self.max_heap_bytes == 0
            || self.max_stack_slots == 0
            || self.max_call_depth == 0
            || self.max_live_generators == 0
            || self.max_collection_entries == 0
        {
            return Err(Error::Sandbox("all limits must be non-zero".into()));
        }
        Ok(())
    }

    /// A manifest asking for a bigger VM stack than the sandbox
    /// allows is refused, never silently shrunk.
    pub fn check_manifest(&self, manifest: &ScriptManifest) -> Result<()> {
        self.validate()?;
        if manifest.stack_slots > self.max_stack_slots {
            return Err(Error::Sandbox(format!(
                "manifest `{}` requests {} stack slots, sandbox allows {}",
                manifest.name, manifest.stack_slots, self.max_stack_slots
            )));
        }
        Ok(())
    }

    pub fn check_collection(&self, entries: u64) -> Result<()> {
        if entries > self.max_collection_entries {
            return Err(Error::Sandbox(format!(
                "collection of {entries} entries > {}",
                self.max_collection_entries
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_validation() {
        SandboxLimits::default().validate().unwrap();
        assert!(SandboxLimits { fuel: 0, ..Default::default() }.validate().is_err());
        assert!(SandboxLimits { max_live_generators: 0, ..Default::default() }
            .validate()
            .is_err());

        let big = ScriptManifest::parse("name = m\nversion = 0.1.0\nstack_slots = 4096\n").unwrap();
        assert!(SandboxLimits::default().check_manifest(&big).is_err());
        let ok = SandboxLimits { max_stack_slots: 8192, ..Default::default() };
        ok.check_manifest(&big).unwrap();
        assert!(ok.check_collection(100_001).is_err());
        ok.check_collection(100_000).unwrap();
    }
}
