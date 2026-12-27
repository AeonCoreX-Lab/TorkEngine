//! Long-term static identity keys (X25519, RFC 7748).
//!
//! Every peer (player client, game server, relay) owns one static
//! keypair. The public half is the peer's identity: it is what the
//! Noise IK handshake authenticates, what an allowlist checks, and
//! what a player can pin for a server (like WireGuard peer keys).
//! The secret half never leaves the device; [`Identity::to_bytes`]
//! exists only so the engine can persist it in its own protected
//! storage.
//!
//! All curve arithmetic is `x25519-dalek` (BSD-3-Clause); no
//! cryptography is hand-rolled in this crate.

use rand_core::OsRng;
use x25519_dalek::{PublicKey, StaticSecret};

/// A peer's long-term X25519 static keypair.
pub struct Identity {
    secret: StaticSecret,
    public: PublicKey,
}

impl Identity {
    /// Generate a fresh identity from the OS CSPRNG.
    pub fn generate() -> Identity {
        let secret = StaticSecret::random_from_rng(OsRng);
        let public = PublicKey::from(&secret);
        Identity { secret, public }
    }

    /// Restore an identity persisted with [`Identity::to_bytes`].
    pub fn from_bytes(bytes: [u8; 32]) -> Identity {
        let secret = StaticSecret::from(bytes);
        let public = PublicKey::from(&secret);
        Identity { secret, public }
    }

    /// Secret key bytes for protected persistence. Treat like a
    /// password: whoever holds these can impersonate the peer.
    pub fn to_bytes(&self) -> [u8; 32] {
        self.secret.to_bytes()
    }

    /// Public identity bytes — safe to share, pin, and allowlist.
    pub fn public_bytes(&self) -> [u8; 32] {
        *self.public.as_bytes()
    }
}

impl std::fmt::Debug for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never print secret material.
        write!(f, "Identity({:02x?}…)", &self.public_bytes()[..4])
    }
}

/// Short human-checkable fingerprint of a public identity, e.g. for
/// "verify this server key" UI. First 8 bytes as grouped hex; this is
/// a display aid, not a security boundary — compare full keys in code.
pub fn fingerprint(public: &[u8; 32]) -> String {
    public[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .chunks(2)
        .map(|c| c.join(""))
        .collect::<Vec<_>>()
        .join("-")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generate_and_restore_roundtrip() {
        let id = Identity::generate();
        let restored = Identity::from_bytes(id.to_bytes());
        assert_eq!(id.public_bytes(), restored.public_bytes());
        assert_ne!(id.public_bytes(), Identity::generate().public_bytes());
    }

    #[test]
    fn debug_never_shows_secret() {
        let id = Identity::from_bytes([7u8; 32]);
        let dbg = format!("{id:?}");
        assert!(!dbg.contains("07070707"));
    }
}
