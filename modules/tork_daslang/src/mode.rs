use crate::error::{Error, Result};
use std::fmt;
use std::str::FromStr;

/// daslang execution tier. Upstream offers a tree interpreter, AOT
/// compilation to C++, and JIT via LLVM, plus a hybrid mode where
/// unchanged functions stay AOT and changed ones interpret.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExecutionMode {
    Interpreter,
    Aot,
    Jit,
    Hybrid,
}
impl ExecutionMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Interpreter => "interpreter",
            Self::Aot => "aot",
            Self::Jit => "jit",
            Self::Hybrid => "hybrid",
        }
    }
    pub fn supports_hot_reload(self) -> bool {
        matches!(self, Self::Interpreter | Self::Hybrid)
    }
}
impl fmt::Display for ExecutionMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(self.as_str()) }
}
impl FromStr for ExecutionMode {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "interpreter" | "interp" => Ok(Self::Interpreter),
            "aot" => Ok(Self::Aot),
            "jit" => Ok(Self::Jit),
            "hybrid" => Ok(Self::Hybrid),
            other => Err(Error::Mode(format!("unknown mode `{other}` (interpreter|aot|jit|hybrid)"))),
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ModeConstraints {
    /// Closed platforms require AOT (no JIT/interpreter shipping).
    pub aot_required: bool,
    pub jit_available: bool,
    pub hot_reload_wanted: bool,
    pub release_build: bool,
}

/// Pick a mode honouring constraints; an explicitly requested mode
/// that violates them is an error, never silently downgraded.
pub fn select_mode(requested: Option<ExecutionMode>, c: ModeConstraints) -> Result<ExecutionMode> {
    if let Some(m) = requested {
        if c.aot_required && m != ExecutionMode::Aot {
            return Err(Error::Mode(format!("mode {m} not allowed: platform requires aot")));
        }
        if m == ExecutionMode::Jit && !c.jit_available {
            return Err(Error::Mode("jit requested but LLVM JIT is not available".into()));
        }
        if c.hot_reload_wanted && !m.supports_hot_reload() {
            return Err(Error::Mode(format!("mode {m} does not support hot reload")));
        }
        return Ok(m);
    }
    Ok(if c.aot_required {
        ExecutionMode::Aot
    } else if c.hot_reload_wanted && c.release_build {
        ExecutionMode::Hybrid
    } else if c.hot_reload_wanted {
        ExecutionMode::Interpreter
    } else if c.release_build && c.jit_available {
        ExecutionMode::Jit
    } else if c.release_build {
        ExecutionMode::Aot
    } else {
        ExecutionMode::Interpreter
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selection_rules() {
        let dev = ModeConstraints { hot_reload_wanted: true, ..Default::default() };
        assert_eq!(select_mode(None, dev).unwrap(), ExecutionMode::Interpreter);
        let console = ModeConstraints { aot_required: true, ..Default::default() };
        assert_eq!(select_mode(None, console).unwrap(), ExecutionMode::Aot);
        assert!(select_mode(Some(ExecutionMode::Jit), console).is_err());
        assert!(select_mode(Some(ExecutionMode::Jit), ModeConstraints::default()).is_err());
        assert_eq!("hybrid".parse::<ExecutionMode>().unwrap(), ExecutionMode::Hybrid);
        assert!("lua".parse::<ExecutionMode>().is_err());
    }
}
