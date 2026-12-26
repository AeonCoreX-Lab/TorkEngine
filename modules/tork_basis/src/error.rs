//! Error type shared by every tork_basis module.

use std::fmt;

/// Everything that can go wrong while parsing, writing or planning
/// around a KTX2 / Basis Universal texture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BasisError {
    /// File is shorter than a structure it claims to contain.
    Truncated { what: &'static str, needed: usize, have: usize },
    /// The 12-byte KTX2 identifier does not match.
    BadIdentifier,
    /// A header field holds a value the KTX2 specification forbids.
    InvalidHeader(&'static str),
    /// `supercompressionScheme` is not one of 0..=3.
    UnknownSupercompression(u32),
    /// A section offset/length pair points outside the file.
    SectionOutOfBounds { what: &'static str, offset: u64, length: u64, file_len: u64 },
    /// Two sections (header, DFD, KVD, SGD, a mip level) overlap.
    OverlappingSections { a: &'static str, b: &'static str },
    /// The Data Format Descriptor is malformed or inconsistent.
    InvalidDfd(&'static str),
    /// The key/value data is malformed.
    InvalidKvd(&'static str),
    /// The BasisLZ supercompression global data is malformed.
    InvalidSgd(&'static str),
    /// A mip level index entry is inconsistent (lengths, ordering).
    InvalidLevel(&'static str),
    /// Writer input cannot be represented as a valid KTX2 file.
    InvalidInput(&'static str),
    /// A texture does not fit the requested atlas page.
    AtlasOverflow { width: u32, height: u32 },
    /// The `basis-ffi` feature is off, so no native codec is
    /// linked; this crate never pretends to encode or transcode.
    CodecQueued,
    /// The linked native codec reported a failure.
    CodecFailed(&'static str),
}

impl fmt::Display for BasisError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BasisError::Truncated { what, needed, have } => {
                write!(f, "truncated {what}: need {needed} bytes, have {have}")
            }
            BasisError::BadIdentifier => write!(f, "not a KTX2 file (bad identifier)"),
            BasisError::InvalidHeader(m) => write!(f, "invalid KTX2 header: {m}"),
            BasisError::UnknownSupercompression(v) => {
                write!(f, "unknown supercompressionScheme {v}")
            }
            BasisError::SectionOutOfBounds { what, offset, length, file_len } => write!(
                f,
                "{what} section [{offset}, +{length}) exceeds file length {file_len}"
            ),
            BasisError::OverlappingSections { a, b } => {
                write!(f, "sections {a} and {b} overlap")
            }
            BasisError::InvalidDfd(m) => write!(f, "invalid DFD: {m}"),
            BasisError::InvalidKvd(m) => write!(f, "invalid key/value data: {m}"),
            BasisError::InvalidSgd(m) => write!(f, "invalid BasisLZ global data: {m}"),
            BasisError::InvalidLevel(m) => write!(f, "invalid mip level: {m}"),
            BasisError::InvalidInput(m) => write!(f, "invalid input: {m}"),
            BasisError::AtlasOverflow { width, height } => {
                write!(f, "texture {width}x{height} does not fit the atlas page")
            }
            BasisError::CodecQueued => write!(
                f,
                "native Basis codec not linked: enable the basis-ffi feature"
            ),
            BasisError::CodecFailed(m) => write!(f, "native Basis codec failed: {m}"),
        }
    }
}

impl std::error::Error for BasisError {}

pub type Result<T> = std::result::Result<T, BasisError>;

/// Little-endian readers shared by the parsers. Callers bounds-check
/// before calling; these never panic on a checked slice.
pub(crate) fn u16le(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
pub(crate) fn u32le(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}
pub(crate) fn u64le(b: &[u8], at: usize) -> u64 {
    let mut v = [0u8; 8];
    v.copy_from_slice(&b[at..at + 8]);
    u64::from_le_bytes(v)
}
pub(crate) fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}
pub(crate) fn put_u64(out: &mut Vec<u8>, v: u64) {
    out.extend_from_slice(&v.to_le_bytes());
}
