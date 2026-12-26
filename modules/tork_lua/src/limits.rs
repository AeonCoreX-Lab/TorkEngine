use crate::error::{Error, Result};

/// Hard sandbox budgets. Every field must be non-zero: zero is a
/// configuration error, never "unlimited".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SandboxLimits {
    /// Max Lua VM instructions per load/call, enforced by a debug
    /// hook firing every `hook_interval` instructions. The budget is
    /// therefore exceeded by at most one hook interval before abort.
    pub max_instructions: u64,
    pub hook_interval: u32,
    /// Max bytes allocated inside the Lua state (mlua allocator cap).
    pub memory_bytes: usize,
    /// Max script source size accepted by `load_script`.
    pub max_source_bytes: usize,
    /// Max arguments in one host/script call.
    pub max_args: usize,
    /// Max nesting depth when converting tables across the boundary.
    pub max_table_depth: usize,
    /// Max entries in one converted table/list.
    pub max_table_entries: usize,
    /// Max bytes in one converted string.
    pub max_string_bytes: usize,
}

impl Default for SandboxLimits {
    fn default() -> Self {
        Self {
            max_instructions: 10_000_000,
            hook_interval: 10_000,
            memory_bytes: 16 * 1024 * 1024,
            max_source_bytes: 1024 * 1024,
            max_args: 64,
            max_table_depth: 16,
            max_table_entries: 4096,
            max_string_bytes: 1024 * 1024,
        }
    }
}

impl SandboxLimits {
    pub fn validate(&self) -> Result<()> {
        let fields: [(&str, u64); 8] = [
            ("max_instructions", self.max_instructions),
            ("hook_interval", self.hook_interval as u64),
            ("memory_bytes", self.memory_bytes as u64),
            ("max_source_bytes", self.max_source_bytes as u64),
            ("max_args", self.max_args as u64),
            ("max_table_depth", self.max_table_depth as u64),
            ("max_table_entries", self.max_table_entries as u64),
            ("max_string_bytes", self.max_string_bytes as u64),
        ];
        for (name, v) in fields {
            if v == 0 {
                return Err(Error::Limits(format!(
                    "{name} must be non-zero (zero is not unlimited)"
                )));
            }
        }
        if self.hook_interval as u64 > self.max_instructions {
            return Err(Error::Limits(
                "hook_interval must not exceed max_instructions".into(),
            ));
        }
        // The interpreter itself needs a working set; a cap below
        // this would fail VM creation with a confusing error.
        if self.memory_bytes < 64 * 1024 {
            return Err(Error::Limits(
                "memory_bytes must be at least 65536 for the Lua state itself".into(),
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_valid_zero_rejected() {
        assert!(SandboxLimits::default().validate().is_ok());
        let mut l = SandboxLimits::default();
        l.max_instructions = 0;
        assert!(matches!(l.validate(), Err(Error::Limits(_))));
        let mut l = SandboxLimits::default();
        l.memory_bytes = 1024;
        assert!(l.validate().is_err());
    }
}
