//! Error types for the texture streaming manager.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TexStreamError {
    /// A texture with this id is already registered.
    DuplicateTexture(u64),
    /// No texture with this id is registered.
    UnknownTexture(u64),
    /// Mip level outside the texture's chain.
    InvalidMipLevel { texture: u64, level: u32, levels: u32 },
    /// Descriptor is internally inconsistent (message says why).
    InvalidDescriptor(String),
    /// Completion reported for a request that is not in flight.
    NotInFlight { texture: u64, level: u32 },
}

impl fmt::Display for TexStreamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TexStreamError::DuplicateTexture(id) => write!(f, "texture {id} already registered"),
            TexStreamError::UnknownTexture(id) => write!(f, "unknown texture {id}"),
            TexStreamError::InvalidMipLevel { texture, level, levels } => {
                write!(f, "texture {texture}: mip {level} outside chain of {levels}")
            }
            TexStreamError::InvalidDescriptor(m) => write!(f, "invalid texture descriptor: {m}"),
            TexStreamError::NotInFlight { texture, level } => {
                write!(f, "texture {texture} mip {level} is not in flight")
            }
        }
    }
}

impl std::error::Error for TexStreamError {}
pub type Result<T> = std::result::Result<T, TexStreamError>;
