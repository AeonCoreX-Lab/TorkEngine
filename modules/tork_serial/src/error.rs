use std::fmt;

/// Why a buffer could not be read as a TorkEngine save.
#[derive(Debug)]
pub enum Error {
    /// Buffer too short, or the `TKSV` file identifier is missing —
    /// not one of our saves (or a pre-identifier format).
    BadIdentifier,
    /// FlatBuffers verification failed: offsets/vtables/strings point
    /// outside the buffer or are malformed. Corrupt or hostile input.
    Invalid(flatbuffers::InvalidFlatbuffer),
    /// Save was written by a newer schema than this build understands.
    UnsupportedVersion(u32),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::BadIdentifier => write!(f, "missing TKSV file identifier"),
            Error::Invalid(e) => write!(f, "invalid flatbuffer: {e:?}"),
            Error::UnsupportedVersion(v) => {
                write!(f, "save version {v} newer than supported {}", crate::CURRENT_VERSION)
            }
        }
    }
}

impl std::error::Error for Error {}

impl From<flatbuffers::InvalidFlatbuffer> for Error {
    fn from(e: flatbuffers::InvalidFlatbuffer) -> Self {
        Error::Invalid(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;
