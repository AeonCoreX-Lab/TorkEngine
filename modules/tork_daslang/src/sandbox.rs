use crate::error::{Error, Result};
use std::time::Duration;

/// Per-invocation resource ceilings handed to the (future) native
/// runtime and enforced host-side for accounting. Zero means the
/// dimension is not permitted at all, not "unlimited" — unlimited
/// must be spelled `u64::MAX` by the host, deliberately.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SandboxLimits {
    /// Instruction budget for one script call.
    pub fuel: u64,
    /// Wall-clock budget for one script call.
    pub max_time: Duration,
    /// Heap bytes a script may hold at once.
    pub max_memory_bytes: u64,
    pub max_call_depth: u32,
}
impl Default for SandboxLimits {
    fn default() -> Self {
        Self {
            fuel: 1_000_000,
            max_time: Duration::from_millis(8),
            max_memory_bytes: 16 * 1024 * 1024,
            max_call_depth: 64,
        }
    }
}
impl SandboxLimits {
    pub fn validate(&self) -> Result<()> {
        if self.fuel == 0 || self.max_time.is_zero() || self.max_memory_bytes == 0 || self.max_call_depth == 0 {
            return Err(Error::Sandbox("all limits must be non-zero".into()));
        }
        Ok(())
    }
}

/// Running accounting against `SandboxLimits`. Time is injected
/// (`elapsed`) so tests and deterministic replays stay exact; the
/// native runtime will feed a real clock through the same gate.
#[derive(Debug, Clone)]
pub struct Budget {
    limits: SandboxLimits,
    fuel_used: u64,
    memory_bytes: u64,
    depth: u32,
}
impl Budget {
    pub fn new(limits: SandboxLimits) -> Result<Self> {
        limits.validate()?;
        Ok(Self { limits, fuel_used: 0, memory_bytes: 0, depth: 0 })
    }
    pub fn consume_fuel(&mut self, amount: u64) -> Result<()> {
        let next = self.fuel_used.checked_add(amount).ok_or_else(|| Error::Sandbox("fuel overflow".into()))?;
        if next > self.limits.fuel {
            return Err(Error::Sandbox(format!("fuel {next} > {}", self.limits.fuel)));
        }
        self.fuel_used = next;
        Ok(())
    }
    pub fn alloc(&mut self, bytes: u64) -> Result<()> {
        let next = self
            .memory_bytes
            .checked_add(bytes)
            .ok_or_else(|| Error::Sandbox("memory overflow".into()))?;
        if next > self.limits.max_memory_bytes {
            return Err(Error::Sandbox(format!(
                "memory {next} > {} bytes",
                self.limits.max_memory_bytes
            )));
        }
        self.memory_bytes = next;
        Ok(())
    }
    pub fn free(&mut self, bytes: u64) {
        self.memory_bytes = self.memory_bytes.saturating_sub(bytes);
    }
    pub fn enter_call(&mut self) -> Result<()> {
        if self.depth + 1 > self.limits.max_call_depth {
            return Err(Error::Sandbox(format!(
                "call depth {} > {}",
                self.depth + 1,
                self.limits.max_call_depth
            )));
        }
        self.depth += 1;
        Ok(())
    }
    pub fn exit_call(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }
    pub fn check_elapsed(&self, elapsed: Duration) -> Result<()> {
        if elapsed > self.limits.max_time {
            return Err(Error::Sandbox(format!("time {elapsed:?} > {:?}", self.limits.max_time)));
        }
        Ok(())
    }
    pub fn fuel_used(&self) -> u64 {
        self.fuel_used
    }
    pub fn memory_bytes(&self) -> u64 {
        self.memory_bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn budget_gates() {
        let limits = SandboxLimits { fuel: 10, max_memory_bytes: 100, max_call_depth: 2, max_time: Duration::from_millis(5) };
        let mut b = Budget::new(limits).unwrap();
        b.consume_fuel(10).unwrap();
        assert!(b.consume_fuel(1).is_err());
        b.alloc(100).unwrap();
        assert!(b.alloc(1).is_err());
        b.free(50);
        b.alloc(50).unwrap();
        b.enter_call().unwrap();
        b.enter_call().unwrap();
        assert!(b.enter_call().is_err());
        assert!(b.check_elapsed(Duration::from_millis(6)).is_err());
        assert!(Budget::new(SandboxLimits { fuel: 0, ..limits }).is_err());
    }
}
