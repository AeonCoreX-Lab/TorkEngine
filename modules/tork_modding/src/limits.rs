use crate::error::{Error, Result};

/// Hard resource bounds for one mod run. Every bound is enforced by
/// the VM itself; exceeding any of them is a clean `Error`, never a
/// hang, an OOM or a host crash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Total instruction budget. Each instruction costs 1 fuel, a host
    /// call costs `1 + host_call_fuel`. Fuel is a deterministic
    /// instruction count, not wall-clock time.
    pub fuel: u64,
    pub host_call_fuel: u64,
    /// Maximum operand-stack depth.
    pub max_stack: usize,
    /// Linear memory starts with this many `i64` cells.
    pub initial_memory_cells: usize,
    /// `alloc` may grow memory up to this many cells, never beyond.
    pub max_memory_cells: usize,
    /// Maximum call-frame depth (the entry frame counts as 1).
    pub max_call_depth: usize,
    /// Locals per call frame.
    pub max_locals: usize,
    /// Maximum arguments to one host call.
    pub max_host_args: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            fuel: 100_000,
            host_call_fuel: 10,
            max_stack: 1_024,
            initial_memory_cells: 256,
            max_memory_cells: 4_096,
            max_call_depth: 64,
            max_locals: 64,
            max_host_args: 16,
        }
    }
}

impl Limits {
    pub fn validate(&self) -> Result<()> {
        if self.fuel == 0 {
            return Err(Error::InvalidLimits("fuel must be > 0".into()));
        }
        if self.max_stack == 0 {
            return Err(Error::InvalidLimits("max_stack must be > 0".into()));
        }
        if self.initial_memory_cells > self.max_memory_cells {
            return Err(Error::InvalidLimits(format!(
                "initial_memory_cells ({}) exceeds max_memory_cells ({})",
                self.initial_memory_cells, self.max_memory_cells
            )));
        }
        if self.max_call_depth == 0 {
            return Err(Error::InvalidLimits("max_call_depth must be > 0".into()));
        }
        if self.max_locals == 0 {
            return Err(Error::InvalidLimits("max_locals must be > 0".into()));
        }
        Ok(())
    }
}
