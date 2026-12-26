use std::fmt;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Assemble { line: usize, message: String },
    Manifest { line: usize, message: String },
    /// A manifest asked for a capability that can never be granted
    /// (filesystem, network, process, environment, ...).
    ForbiddenPermission(String),
    UnknownPermission(String),
    /// Manifest requested permissions the host policy does not allow,
    /// or a host call needs a permission the mod did not declare.
    PermissionDenied { permission: String, context: String },
    InvalidLimits(String),
    InvalidProgram(String),
    FuelExhausted { pc: usize, limit: u64 },
    StackUnderflow { pc: usize },
    StackOverflow { limit: usize },
    MemoryLimit { requested_cells: usize, limit: usize },
    MemoryOutOfBounds { address: i64, memory_cells: usize },
    CallDepthLimit { limit: usize },
    LocalOutOfBounds { index: usize, limit: usize },
    HostNotWhitelisted(String),
    HostArityMismatch { name: String, expected: usize, got: usize },
    HostError { name: String, message: String },
    DuplicateHost(String),
    DivisionByZero,
    ArithmeticOverflow,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Assemble { line, message } => write!(f, "assemble error at line {line}: {message}"),
            Error::Manifest { line, message } => write!(f, "manifest error at line {line}: {message}"),
            Error::ForbiddenPermission(p) => {
                write!(f, "permission '{p}' is forbidden in the mod sandbox and can never be granted")
            }
            Error::UnknownPermission(p) => write!(f, "unknown permission '{p}'"),
            Error::PermissionDenied { permission, context } => {
                write!(f, "permission '{permission}' denied ({context})")
            }
            Error::InvalidLimits(m) => write!(f, "invalid limits: {m}"),
            Error::InvalidProgram(m) => write!(f, "invalid program: {m}"),
            Error::FuelExhausted { pc, limit } => {
                write!(f, "fuel exhausted at pc {pc} (limit {limit})")
            }
            Error::StackUnderflow { pc } => write!(f, "stack underflow at pc {pc}"),
            Error::StackOverflow { limit } => write!(f, "operand stack overflow (limit {limit})"),
            Error::MemoryLimit { requested_cells, limit } => {
                write!(f, "memory limit: requested {requested_cells} cells, limit {limit}")
            }
            Error::MemoryOutOfBounds { address, memory_cells } => {
                write!(f, "memory address {address} out of bounds ({memory_cells} cells)")
            }
            Error::CallDepthLimit { limit } => write!(f, "call depth limit ({limit}) exceeded"),
            Error::LocalOutOfBounds { index, limit } => {
                write!(f, "local {index} out of bounds (limit {limit})")
            }
            Error::HostNotWhitelisted(name) => {
                write!(f, "host function '{name}' is not whitelisted")
            }
            Error::HostArityMismatch { name, expected, got } => {
                write!(f, "host function '{name}' expects {expected} args, got {got}")
            }
            Error::HostError { name, message } => write!(f, "host function '{name}' failed: {message}"),
            Error::DuplicateHost(name) => write!(f, "host function '{name}' already registered"),
            Error::DivisionByZero => write!(f, "division by zero"),
            Error::ArithmeticOverflow => write!(f, "arithmetic overflow"),
        }
    }
}

impl std::error::Error for Error {}
