//! Error types for material parameter collections.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MaterialError {
    /// No parameter with this name in the collection.
    UnknownParameter { collection: String, parameter: String },
    /// Parameter exists but holds a different type than requested.
    TypeMismatch {
        collection: String,
        parameter: String,
        expected: &'static str,
        actual: &'static str,
    },
    /// Parameter already defined in the collection.
    DuplicateParameter { collection: String, parameter: String },
    /// No collection with this name in the system.
    UnknownCollection(String),
    /// Collection already exists in the system.
    DuplicateCollection(String),
    /// Invalid value (e.g. non-finite float, bad transition duration).
    InvalidValue(String),
}

impl fmt::Display for MaterialError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MaterialError::UnknownParameter { collection, parameter } => {
                write!(f, "collection '{collection}' has no parameter '{parameter}'")
            }
            MaterialError::TypeMismatch { collection, parameter, expected, actual } => write!(
                f,
                "parameter '{parameter}' in '{collection}' is {actual}, not {expected}"
            ),
            MaterialError::DuplicateParameter { collection, parameter } => {
                write!(f, "parameter '{parameter}' already defined in '{collection}'")
            }
            MaterialError::UnknownCollection(name) => write!(f, "unknown collection '{name}'"),
            MaterialError::DuplicateCollection(name) => {
                write!(f, "collection '{name}' already exists")
            }
            MaterialError::InvalidValue(m) => write!(f, "invalid value: {m}"),
        }
    }
}

impl std::error::Error for MaterialError {}
pub type Result<T> = std::result::Result<T, MaterialError>;
