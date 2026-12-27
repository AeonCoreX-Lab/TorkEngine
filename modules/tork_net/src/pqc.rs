//! Hybrid post-quantum key exchange (opt-in `pqc` feature):
//! X25519 (RFC 7748) + ML-KEM-768 (NIST FIPS 203), combined with
//! HKDF-SHA-384 (RFC 5869 / FIPS 180-4).
//!
//! This module is additive: the default Noise IK handshake
//! (`Noise_IK_25519_ChaChaPoly_SHA256`) is unchanged, and nothing
//! here runs unless the `pqc` feature is enabled and a caller
//! explicitly performs a hybrid exchange. Engine call-site wiring
//! (making hybrid the negotiated default) is deliberately not done
//! yet — see `docs/pqc.md`.
//!
//! Why hybrid: the session key stays at least as strong as X25519
//! against classical attackers even if ML-KEM were broken, and at
//! least as strong as ML-KEM-768 against a quantum attacker
//! ("harvest now, decrypt later") even though X25519 falls to
//! Shor's algorithm. Both shared secrets are fed to HKDF; neither
//! alone determines the session key. This mirrors the hybrid
//! design deployed by Signal (PQXDH) and TLS 1.3
//! X25519MLKEM768 (draft-ietf-tls-ecdhe-mlkem).
//!
//! Why SHA-384 in the combiner: Grover's algorithm halves the
//! effective preimage strength of a hash, so a 384-bit hash keeps
//! ~192-bit post-quantum preimage resistance, comfortably above
//! ML-KEM-768's NIST category 3 target. Existing SHA-256 uses
//! elsewhere (Noise handshake hash, VFS HMAC) are untouched.
//!
//! Honest limits: the `ml-kem` crate (RustCrypto, pre-1.0) has
//! never been independently audited. ML-KEM here provides
//! confidentiality of the key exchange only — it does not
//! authenticate the peer. Authentication still comes from the
//! existing identity layer (Noise IK static keys); a caller that
//! uses this module standalone MUST authenticate
//! [`HybridPublicKey`] / [`HybridCiphertext`] out of band or via
//! the Noise handshake transcript, otherwise the exchange is
//! vulnerable to active man-in-the-middle. Sizes: ML-KEM-768
//! encapsulation key 1184 B, ciphertext 1088 B, shared secret
//! 32 B (FIPS 203 Table 2) — handshake messages therefore exceed
//! one datagram and rely on tork_net's existing fragmentation /
//! reassembly, exactly as large reliable messages already do.

use hkdf::Hkdf;
use ml_kem::{
    kem::{Decapsulate, Encapsulate, Kem},
    EncapsulationKey, KeyExport, MlKem768,
};
use rand_core::OsRng;
use sha2::Sha384;
use x25519_dalek::{PublicKey, StaticSecret};

use crate::error::{NetError, Result};
use crate::session::SessionKeys;

/// Domain-separation identifier for this suite. Bound into every
/// HKDF salt/info string so keys can never be confused with the
/// classical suite or a future suite.
pub const CRYPTO_SUITE_ID: &str = "v1_hybrid_x25519_mlkem768";

/// Wire byte identifying this suite in a negotiated handshake.
/// `0x01` is reserved for the classical Noise IK suite.
pub const CRYPTO_SUITE_WIRE_ID: u8 = 0x02;

/// ML-KEM-768 encapsulation (public) key length (FIPS 203).
pub const MLKEM768_PUBLIC_KEY_LEN: usize = 1184;
/// ML-KEM-768 ciphertext length (FIPS 203).
pub const MLKEM768_CIPHERTEXT_LEN: usize = 1088;
/// ML-KEM shared-secret length (all parameter sets).
pub const MLKEM_SHARED_SECRET_LEN: usize = 32;
/// ML-KEM decapsulation-key seed length (preferred private form).
pub const MLKEM_SEED_LEN: usize = 64;

/// A hybrid public key: X25519 public key + ML-KEM-768
/// encapsulation key. 32 + 1184 = 1216 bytes on the wire.
#[derive(Clone, PartialEq, Eq)]
pub struct HybridPublicKey {
    pub x25519: [u8; 32],
    pub mlkem768: [u8; MLKEM768_PUBLIC_KEY_LEN],
}

impl HybridPublicKey {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(32 + MLKEM768_PUBLIC_KEY_LEN);
        out.extend_from_slice(&self.x25519);
        out.extend_from_slice(&self.mlkem768);
        out
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() != 32 + MLKEM768_PUBLIC_KEY_LEN {
            return Err(NetError::Malformed("hybrid public key wrong length"));
        }
        let mut x25519 = [0u8; 32];
        x25519.copy_from_slice(&bytes[..32]);
        let mut mlkem768 = [0u8; MLKEM768_PUBLIC_KEY_LEN];
        mlkem768.copy_from_slice(&bytes[32..]);
        Ok(Self { x25519, mlkem768 })
    }
}

impl std::fmt::Debug for HybridPublicKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "HybridPublicKey(x25519={:02x?}…)", &self.x25519[..4])
    }
}

/// What the initiator sends back: its ephemeral X25519 public key
/// plus the ML-KEM-768 ciphertext encapsulated to the responder.
/// 32 + 1088 = 1120 bytes on the wire.
#[derive(Clone, PartialEq, Eq)]
pub struct HybridCiphertext {
    pub x25519_ephemeral: [u8; 32],
    pub mlkem768: [u8; MLKEM768_CIPHERTEXT_LEN],
}

impl HybridCiphertext {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(32 + MLKEM768_CIPHERTEXT_LEN);
        out.extend_from_slice(&self.x25519_ephemeral);
        out.extend_from_slice(&self.mlkem768);
        out
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() != 32 + MLKEM768_CIPHERTEXT_LEN {
            return Err(NetError::Malformed("hybrid ciphertext wrong length"));
        }
        let mut x25519_ephemeral = [0u8; 32];
        x25519_ephemeral.copy_from_slice(&bytes[..32]);
        let mut mlkem768 = [0u8; MLKEM768_CIPHERTEXT_LEN];
        mlkem768.copy_from_slice(&bytes[32..]);
        Ok(Self {
            x25519_ephemeral,
            mlkem768,
        })
    }
}

impl std::fmt::Debug for HybridCiphertext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "HybridCiphertext(x25519={:02x?}…)",
            &self.x25519_ephemeral[..4]
        )
    }
}

/// Responder-side hybrid keypair. The ML-KEM decapsulation key is
/// held as its 64-byte seed (the crate's preferred private form);
/// the X25519 secret never leaves this struct.
pub struct HybridKeypair {
    x25519_secret: StaticSecret,
    mlkem_seed: [u8; MLKEM_SEED_LEN],
    public: HybridPublicKey,
}

impl HybridKeypair {
    /// Generate a fresh keypair from the OS CSPRNG. Use one per
    /// handshake for forward secrecy, as with Noise ephemerals.
    pub fn generate() -> Self {
        let x25519_secret = StaticSecret::random_from_rng(OsRng);
        let (dk, ek) = MlKem768::generate_keypair();
        let mut mlkem_seed = [0u8; MLKEM_SEED_LEN];
        mlkem_seed.copy_from_slice(&dk.to_bytes());
        let mut mlkem768 = [0u8; MLKEM768_PUBLIC_KEY_LEN];
        mlkem768.copy_from_slice(&ek.to_bytes());
        let public = HybridPublicKey {
            x25519: PublicKey::from(&x25519_secret).to_bytes(),
            mlkem768,
        };
        Self {
            x25519_secret,
            mlkem_seed,
            public,
        }
    }

    pub fn public_key(&self) -> &HybridPublicKey {
        &self.public
    }

    /// Responder side: decapsulate the initiator's ciphertext and
    /// derive session keys (send/recv from the responder's view).
    pub fn decapsulate(&self, ct: &HybridCiphertext) -> Result<HybridSessionKeys> {
        let x25519_ss = self
            .x25519_secret
            .diffie_hellman(&PublicKey::from(ct.x25519_ephemeral));
        if !x25519_ss.was_contributory() {
            return Err(NetError::Crypto(
                "non-contributory X25519 public key in hybrid exchange",
            ));
        }
        let dk = ml_kem::DecapsulationKey::<MlKem768>::from_seed(
            ml_kem::array::Array(self.mlkem_seed),
        );
        let mlkem_ss = dk.decapsulate(&ml_kem::array::Array(ct.mlkem768));
        Ok(derive_session_keys(
            x25519_ss.as_bytes(),
            &mlkem_ss,
            &self.public,
            ct,
            false,
        ))
    }
}

impl Drop for HybridKeypair {
    fn drop(&mut self) {
        for byte in self.mlkem_seed.iter_mut() {
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
    }
}

/// Directional session keys with the same shape the existing
/// secure transport consumes (`SessionKeys`): 32-byte send/recv
/// ChaCha20-Poly1305 keys plus a 32-byte handshake hash for
/// channel binding.
pub struct HybridSessionKeys {
    pub send_key: [u8; 32],
    pub recv_key: [u8; 32],
    pub handshake_hash: [u8; 32],
}

impl HybridSessionKeys {
    /// Convert into the transport's `SessionKeys`, attaching the
    /// authenticated peer static key from the identity layer.
    pub fn into_session_keys(self, peer_static: [u8; 32]) -> SessionKeys {
        SessionKeys {
            send_key: self.send_key,
            recv_key: self.recv_key,
            peer_static,
            handshake_hash: self.handshake_hash,
        }
    }
}

impl std::fmt::Debug for HybridSessionKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "HybridSessionKeys(…)")
    }
}

/// Initiator side: encapsulate to the responder's hybrid public
/// key with a fresh ephemeral X25519 keypair. Returns the
/// ciphertext to send and the initiator's session keys.
pub fn encapsulate(
    responder: &HybridPublicKey,
) -> Result<(HybridCiphertext, HybridSessionKeys)> {
    let ek = EncapsulationKey::<MlKem768>::new(&ml_kem::array::Array(responder.mlkem768))
    .map_err(|_| NetError::Crypto("invalid ML-KEM-768 encapsulation key"))?;
    let ephemeral = StaticSecret::random_from_rng(OsRng);
    let x25519_ss = ephemeral.diffie_hellman(&PublicKey::from(responder.x25519));
    if !x25519_ss.was_contributory() {
        return Err(NetError::Crypto(
            "non-contributory X25519 public key in hybrid exchange",
        ));
    }
    let (mlkem_ct, mlkem_ss) = ek.encapsulate();
    let mut mlkem768 = [0u8; MLKEM768_CIPHERTEXT_LEN];
    mlkem768.copy_from_slice(&mlkem_ct);
    let ct = HybridCiphertext {
        x25519_ephemeral: PublicKey::from(&ephemeral).to_bytes(),
        mlkem768,
    };
    let keys = derive_session_keys(x25519_ss.as_bytes(), &mlkem_ss, responder, &ct, true);
    Ok((ct, keys))
}

/// HKDF-SHA-384 combiner. IKM is `x25519_ss ‖ mlkem_ss` (fixed
/// order, both 32 B); the salt binds the suite id and the full
/// transcript (responder public key + ciphertext), so keys are
/// bound to this exact exchange and cannot be replayed into a
/// different one. Direction labels are from the initiator's
/// perspective; the responder swaps send/recv.
fn derive_session_keys(
    x25519_ss: &[u8; 32],
    mlkem_ss: &[u8],
    responder: &HybridPublicKey,
    ct: &HybridCiphertext,
    initiator: bool,
) -> HybridSessionKeys {
    debug_assert_eq!(mlkem_ss.len(), MLKEM_SHARED_SECRET_LEN);
    let mut salt = Vec::with_capacity(
        CRYPTO_SUITE_ID.len() + 32 + MLKEM768_PUBLIC_KEY_LEN + 32 + MLKEM768_CIPHERTEXT_LEN,
    );
    salt.extend_from_slice(CRYPTO_SUITE_ID.as_bytes());
    salt.extend_from_slice(&responder.to_bytes());
    salt.extend_from_slice(&ct.to_bytes());
    let mut ikm = [0u8; 64];
    ikm[..32].copy_from_slice(x25519_ss);
    ikm[32..].copy_from_slice(mlkem_ss);
    let hkdf = Hkdf::<Sha384>::new(Some(&salt), &ikm);
    let expand = |label: &[u8]| {
        let mut info = Vec::with_capacity(CRYPTO_SUITE_ID.len() + 1 + label.len());
        info.extend_from_slice(CRYPTO_SUITE_ID.as_bytes());
        info.push(0);
        info.extend_from_slice(label);
        let mut out = [0u8; 32];
        hkdf.expand(&info, &mut out)
            .expect("32-byte HKDF-SHA-384 output is within limits");
        out
    };
    let initiator_send = expand(b"initiator-to-responder");
    let responder_send = expand(b"responder-to-initiator");
    let handshake_hash = expand(b"handshake-hash");
    let (send_key, recv_key) = if initiator {
        (initiator_send, responder_send)
    } else {
        (responder_send, initiator_send)
    };
    HybridSessionKeys {
        send_key,
        recv_key,
        handshake_hash,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_match_fips_203() {
        let kp = HybridKeypair::generate();
        assert_eq!(kp.public_key().mlkem768.len(), 1184);
        assert_eq!(kp.public_key().to_bytes().len(), 32 + 1184);
        let (ct, _) = encapsulate(kp.public_key()).unwrap();
        assert_eq!(ct.mlkem768.len(), 1088);
        assert_eq!(ct.to_bytes().len(), 32 + 1088);
        assert_eq!(MLKEM_SHARED_SECRET_LEN, 32);
        assert_eq!(CRYPTO_SUITE_ID, "v1_hybrid_x25519_mlkem768");
    }

    #[test]
    fn both_sides_derive_same_session_keys() {
        let responder = HybridKeypair::generate();
        // Round-trip the wire encodings, as a real handshake would.
        let public =
            HybridPublicKey::from_bytes(&responder.public_key().to_bytes()).unwrap();
        let (ct, initiator_keys) = encapsulate(&public).unwrap();
        let ct = HybridCiphertext::from_bytes(&ct.to_bytes()).unwrap();
        let responder_keys = responder.decapsulate(&ct).unwrap();
        assert_eq!(initiator_keys.send_key, responder_keys.recv_key);
        assert_eq!(initiator_keys.recv_key, responder_keys.send_key);
        assert_eq!(initiator_keys.handshake_hash, responder_keys.handshake_hash);
        assert_ne!(initiator_keys.send_key, initiator_keys.recv_key);
        // Shape-compatible with the existing secure transport.
        let session = initiator_keys.into_session_keys([7u8; 32]);
        assert_eq!(session.peer_static, [7u8; 32]);
        assert_eq!(session.send_key, responder_keys.recv_key);
    }

    #[test]
    fn tampered_ciphertext_gives_different_key_implicit_rejection() {
        // ML-KEM decapsulation never errors on a tampered
        // ciphertext (FIPS 203 implicit rejection): it derives a
        // pseudorandom secret, so the session keys simply won't
        // match and AEAD verification will fail downstream.
        let responder = HybridKeypair::generate();
        let (mut ct, initiator_keys) = encapsulate(responder.public_key()).unwrap();
        ct.mlkem768[0] ^= 1;
        let responder_keys = responder.decapsulate(&ct).unwrap();
        assert_ne!(initiator_keys.send_key, responder_keys.recv_key);
        assert_ne!(initiator_keys.handshake_hash, responder_keys.handshake_hash);
    }

    #[test]
    fn wrong_responder_key_gives_different_key() {
        let responder = HybridKeypair::generate();
        let stranger = HybridKeypair::generate();
        let (ct, initiator_keys) = encapsulate(responder.public_key()).unwrap();
        let stranger_keys = stranger.decapsulate(&ct).unwrap();
        assert_ne!(initiator_keys.send_key, stranger_keys.recv_key);
    }

    #[test]
    fn each_exchange_is_fresh() {
        let responder = HybridKeypair::generate();
        let (_, a) = encapsulate(responder.public_key()).unwrap();
        let (_, b) = encapsulate(responder.public_key()).unwrap();
        assert_ne!(a.send_key, b.send_key);
    }

    #[test]
    fn malformed_wire_bytes_rejected() {
        assert!(HybridPublicKey::from_bytes(&[0u8; 100]).is_err());
        assert!(HybridCiphertext::from_bytes(&[0u8; 100]).is_err());
    }
}
