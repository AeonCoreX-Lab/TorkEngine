use std::fmt;

/// Errors returned by every tork_compress entry point. Corruption is always
/// reported, never silently decoded into wrong bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompressError {
    /// Magic bytes do not match the expected container.
    BadMagic,
    /// Container version this build does not understand.
    UnsupportedVersion(u16),
    /// Codec tag byte is not a known codec.
    UnknownCodec(u8),
    /// Compression level outside the codec's accepted range.
    InvalidLevel { codec: &'static str, level: i32 },
    /// Input ended before a complete frame/entry was present.
    Truncated,
    /// Stored CRC-32 does not match the decoded (or raw) bytes.
    CrcMismatch { expected: u32, actual: u32 },
    /// The underlying codec rejected the payload.
    Codec(String),
    /// Decoded length differs from the length recorded in the header.
    LengthMismatch { expected: u64, actual: u64 },
    /// Save-pack entry name is empty, absolute, or contains `..`.
    InvalidEntryName(String),
    /// Save-pack already contains an entry with this name.
    DuplicateEntry(String),
    /// Save-pack has no entry with this name.
    EntryNotFound(String),
    /// Extra bytes after the end of a container.
    TrailingBytes(usize),
}

impl fmt::Display for CompressError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CompressError::BadMagic => write!(f, "bad magic bytes"),
            CompressError::UnsupportedVersion(v) => write!(f, "unsupported container version {v}"),
            CompressError::UnknownCodec(tag) => write!(f, "unknown codec tag {tag}"),
            CompressError::InvalidLevel { codec, level } => {
                write!(f, "invalid {codec} level {level}")
            }
            CompressError::Truncated => write!(f, "input truncated"),
            CompressError::CrcMismatch { expected, actual } => {
                write!(f, "crc32 mismatch: expected {expected:#010x}, got {actual:#010x}")
            }
            CompressError::Codec(msg) => write!(f, "codec error: {msg}"),
            CompressError::LengthMismatch { expected, actual } => {
                write!(f, "length mismatch: expected {expected}, got {actual}")
            }
            CompressError::InvalidEntryName(name) => write!(f, "invalid entry name {name:?}"),
            CompressError::DuplicateEntry(name) => write!(f, "duplicate entry {name:?}"),
            CompressError::EntryNotFound(name) => write!(f, "entry not found {name:?}"),
            CompressError::TrailingBytes(n) => write!(f, "{n} trailing bytes after container"),
        }
    }
}

impl std::error::Error for CompressError {}

pub type Result<T> = std::result::Result<T, CompressError>;
