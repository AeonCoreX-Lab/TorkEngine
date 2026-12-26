//! Error types for the PSO cache.

use std::fmt;

/// Errors produced by descriptor validation and manifest handling.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PsoError {
    /// Descriptor is internally inconsistent (message says why).
    InvalidDescriptor(String),
    /// Manifest bytes do not start with the expected magic.
    BadMagic,
    /// Manifest format version is newer than this crate understands.
    UnsupportedManifestVersion(u32),
    /// Manifest payload failed its CRC-32 checksum (corruption).
    ChecksumMismatch { expected: u32, actual: u32 },
    /// Manifest was truncated or a length field overruns the buffer.
    Truncated,
    /// Manifest was written by a different engine or driver version and
    /// must be discarded rather than trusted.
    VersionInvalidated { field: &'static str, manifest: String, current: String },
    /// A descriptor inside a manifest failed to decode.
    CorruptDescriptor(String),
}

impl fmt::Display for PsoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PsoError::InvalidDescriptor(m) => write!(f, "invalid PSO descriptor: {m}"),
            PsoError::BadMagic => write!(f, "bad manifest magic"),
            PsoError::UnsupportedManifestVersion(v) => {
                write!(f, "unsupported manifest version {v}")
            }
            PsoError::ChecksumMismatch { expected, actual } => write!(
                f,
                "manifest checksum mismatch: stored {expected:#010x}, computed {actual:#010x}"
            ),
            PsoError::Truncated => write!(f, "manifest truncated"),
            PsoError::VersionInvalidated { field, manifest, current } => write!(
                f,
                "manifest invalidated: {field} changed ({manifest} -> {current})"
            ),
            PsoError::CorruptDescriptor(m) => write!(f, "corrupt descriptor in manifest: {m}"),
        }
    }
}

impl std::error::Error for PsoError {}

pub type Result<T> = std::result::Result<T, PsoError>;
