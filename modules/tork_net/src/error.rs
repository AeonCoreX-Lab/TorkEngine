//! Error type for tork_net.

use std::fmt;

pub type Result<T> = std::result::Result<T, NetError>;

#[derive(Debug)]
pub enum NetError {
    /// Message exceeds `Config::max_message_bytes`.
    MessageTooLarge { len: usize, max: usize },
    /// Invalid configuration value.
    InvalidConfig(&'static str),
    /// Underlying transport I/O failure.
    Io(std::io::Error),
    /// Malformed wire packet (decode side; connections count and drop these).
    Malformed(&'static str),
    /// Cryptographic failure: AEAD authentication, handshake
    /// rejection, replay, or a session limit. Deliberately coarse —
    /// peers never learn which check failed.
    Crypto(&'static str),
}

impl fmt::Display for NetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NetError::MessageTooLarge { len, max } => {
                write!(f, "message of {len} bytes exceeds maximum of {max} bytes")
            }
            NetError::InvalidConfig(msg) => write!(f, "invalid config: {msg}"),
            NetError::Io(e) => write!(f, "transport io error: {e}"),
            NetError::Malformed(msg) => write!(f, "malformed packet: {msg}"),
            NetError::Crypto(msg) => write!(f, "crypto error: {msg}"),
        }
    }
}

impl std::error::Error for NetError {}

impl From<std::io::Error> for NetError {
    fn from(e: std::io::Error) -> Self {
        NetError::Io(e)
    }
}
