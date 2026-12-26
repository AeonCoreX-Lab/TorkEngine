use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Manifest(String),
    Binding(String),
    SignatureMismatch { function: String, expected: String, got: String },
    UnknownFunction(String),
    UnknownType(String),
    Duplicate(String),
    QueueFull { capacity: usize },
    Sandbox(String),
    Mode(String),
    Io(String),
    /// The `daslang-ffi` feature is off (the default). This is an
    /// optional compile-time tier; nothing is linked or loaded.
    FeatureDisabled,
    /// The native SDK reported a compile/runtime failure.
    Native(String),
    /// Kept for API compatibility; the SDK bridge is
    /// implemented, so nothing returns this today.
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
            Error::UnknownType(n) => write!(f, "unknown host type `{n}`"),
            Error::Duplicate(n) => write!(f, "duplicate registration `{n}`"),
            Error::QueueFull { capacity } => write!(f, "compile queue full (capacity {capacity})"),
            Error::Sandbox(m) => write!(f, "sandbox limit exceeded: {m}"),
            Error::Mode(m) => write!(f, "execution mode error: {m}"),
            Error::Io(m) => write!(f, "io error: {m}"),
            Error::FeatureDisabled => write!(
                f,
                "daslang support is disabled: enable the optional `daslang-ffi` cargo feature (compile-time tier, off by default)"
            ),
            Error::Native(m) => write!(f, "native daslang SDK error: {m}"),
            Error::NotImplemented(what) => write!(f, "not implemented: {what}"),
        }
    }
}
impl std::error::Error for Error {}
pub type Result<T> = std::result::Result<T, Error>;
