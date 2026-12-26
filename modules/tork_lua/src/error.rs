use std::fmt;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The `lua` Cargo feature is off; no interpreter is linked.
    FeatureDisabled,
    Manifest(String),
    Binding(String),
    Limits(String),
    /// Script source rejected before execution (size, bytecode, name).
    Source(String),
    /// Lua compile-time (syntax) error, message from the interpreter.
    Syntax(String),
    /// Lua runtime error (including host-function errors).
    Runtime(String),
    /// Instruction budget exhausted (hook-enforced).
    InstructionLimit { limit: u64 },
    /// Lua allocation would exceed the memory limit.
    MemoryLimit { limit_bytes: usize },
    /// A value crossing the host/script boundary is not representable
    /// as a typed [`crate::ScriptValue`] (function, userdata, cycle,
    /// oversized/deep table, non-UTF-8 string, ...).
    Conversion(String),
    UnknownFunction(String),
    Arity { name: String, expected: String, got: usize },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::FeatureDisabled => write!(
                f,
                "tork_lua: `lua` feature is disabled; no Lua interpreter is linked"
            ),
            Error::Manifest(m) => write!(f, "manifest error: {m}"),
            Error::Binding(m) => write!(f, "binding error: {m}"),
            Error::Limits(m) => write!(f, "sandbox limits error: {m}"),
            Error::Source(m) => write!(f, "script source error: {m}"),
            Error::Syntax(m) => write!(f, "Lua syntax error: {m}"),
            Error::Runtime(m) => write!(f, "Lua runtime error: {m}"),
            Error::InstructionLimit { limit } => {
                write!(f, "Lua instruction limit exceeded ({limit} instructions)")
            }
            Error::MemoryLimit { limit_bytes } => {
                write!(f, "Lua memory limit exceeded ({limit_bytes} bytes)")
            }
            Error::Conversion(m) => write!(f, "value conversion error: {m}"),
            Error::UnknownFunction(n) => write!(f, "no such script function: `{n}`"),
            Error::Arity { name, expected, got } => {
                write!(f, "host function `{name}` expects {expected} argument(s), got {got}")
            }
        }
    }
}

impl std::error::Error for Error {}
