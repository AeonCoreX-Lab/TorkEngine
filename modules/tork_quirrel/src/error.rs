use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Manifest(String),
    Binding(String),
    SignatureMismatch { function: String, expected: String, got: String },
    UnknownFunction(String),
    UnknownClass(String),
    Duplicate(String),
    QueueFull { capacity: usize },
    Sandbox(String),
    Io(String),
    /// The `quirrel-ffi` feature is off (the default). This is an
    /// optional compile-time tier; no VM is linked or loaded.
    FeatureDisabled,
    /// The feature is on but the real Quirrel C++ VM is not built /
    /// linked yet. Explicit and typed — never a silent fallback.
    NotImplemented(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Manifest(m) => write!(f, "manifest error: {m}"),
            Error::Binding(m) => write!(f, "binding error: {m}"),
            Error::SignatureMismatch { function, expected, got } =>
                write!(f, "signature mismatch for `{function}`: expected {expected}, got {got}"),
            Error::UnknownFunction(n) => write!(f, "unknown host function `{n}`"),
            Error::UnknownClass(n) => write!(f, "unknown host class `{n}`"),
            Error::Duplicate(n) => write!(f, "duplicate registration `{n}`"),
            Error::QueueFull { capacity } => write!(f, "compile queue full (capacity {capacity})"),
            Error::Sandbox(m) => write!(f, "sandbox limit exceeded: {m}"),
            Error::Io(m) => write!(f, "io error: {m}"),
            Error::FeatureDisabled => write!(
                f,
                "Quirrel support is disabled: enable the optional `quirrel-ffi` cargo feature (compile-time tier, off by default)"
            ),
            Error::NotImplemented(what) => write!(
                f,
                "not implemented: {what} (real Quirrel VM build/link is queued; no silent fallback)"
            ),
        }
    }
}
impl std::error::Error for Error {}
pub type Result<T> = std::result::Result<T, Error>;
