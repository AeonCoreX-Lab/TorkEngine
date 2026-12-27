//! Post-quantum pack-key wrapping (opt-in `pqc` feature).
//!
//! The default build of tork_vfs stays zero-dependency (own
//! ChaCha20 / SHA-256 / HMAC, XOR-split keys in [`crate::key`]).
//! With `pqc` enabled, a pack key can instead be wrapped for a
//! recipient holding an ML-KEM-768 (NIST FIPS 203) decapsulation
//! key: encapsulate a fresh shared secret to the recipient's
//! encapsulation key, derive a wrap key + nonce with
//! HKDF-SHA-384 (RFC 5869; SHA-384 keeps ~192-bit preimage
//! resistance under Grover, above ML-KEM-768's category-3
//! target), and encrypt the 32-byte pack key with
//! XChaCha20-Poly1305 (the `chacha20poly1305` crate's extended-
//! nonce variant, so the derived 24-byte nonce needs no counter
//! management). The suite id and ciphertext are bound as AEAD
//! associated data.
//!
//! Honest limits: the `ml-kem` crate (RustCrypto, pre-1.0) has
//! never been independently audited. Wrapping protects the pack
//! key in transit / at rest for the named recipient; it does not
//! change the fundamental limit documented in [`crate::key`] —
//! a shipped game binary that can unwrap the key can also be made
//! to reveal it. This is for distributing packs to a recipient
//! (e.g. a store / DLC entitlement holder), not DRM. ML-KEM
//! provides confidentiality only, not sender authentication.

use chacha20poly1305::{
    aead::{Aead, KeyInit, Payload},
    XChaCha20Poly1305, XNonce,
};
use hkdf::Hkdf;
use ml_kem::{
    kem::{Decapsulate, Encapsulate, Kem},
    EncapsulationKey, KeyExport, MlKem768,
};
use sha2::Sha384;

/// ML-KEM-768 encapsulation (public) key length (FIPS 203).
pub const MLKEM768_PUBLIC_KEY_LEN: usize = 1184;
/// ML-KEM-768 ciphertext length (FIPS 203).
pub const MLKEM768_CIPHERTEXT_LEN: usize = 1088;
/// ML-KEM decapsulation-key seed length (preferred private form).
pub const MLKEM_SEED_LEN: usize = 64;
/// Wrapped pack-key length: 32-byte key + 16-byte Poly1305 tag.
pub const WRAPPED_KEY_LEN: usize = 32 + 16;

const HEADER_MAGIC: &[u8; 6] = b"TKPQC1";

/// Crypto suite identifier, stored in every wrapped-key header so
/// future suites can coexist and old packs stay readable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CryptoSuite {
    /// Existing zero-dependency path: ChaCha20 + HMAC-SHA256 pack
    /// encryption with XOR-split key shares. Never appears in a
    /// wrapped-key header (there is nothing to unwrap).
    ClassicalV1,
    /// Network hybrid exchange (tork_net): X25519 + ML-KEM-768.
    /// Named here so both modules share one registry of suite ids.
    HybridX25519MlKem768V1,
    /// This module: ML-KEM-768 encapsulation wrapping a pack key
    /// under XChaCha20-Poly1305, HKDF-SHA-384 derivation.
    MlKem768XChaCha20Poly1305V1,
}

impl CryptoSuite {
    pub fn as_str(&self) -> &'static str {
        match self {
            CryptoSuite::ClassicalV1 => "v1_classical",
            CryptoSuite::HybridX25519MlKem768V1 => "v1_hybrid_x25519_mlkem768",
            CryptoSuite::MlKem768XChaCha20Poly1305V1 => {
                "v1_mlkem768_xchacha20poly1305"
            }
        }
    }

    pub fn from_str_id(id: &str) -> Result<Self, PqcError> {
        match id {
            "v1_classical" => Ok(CryptoSuite::ClassicalV1),
            "v1_hybrid_x25519_mlkem768" => Ok(CryptoSuite::HybridX25519MlKem768V1),
            "v1_mlkem768_xchacha20poly1305" => {
                Ok(CryptoSuite::MlKem768XChaCha20Poly1305V1)
            }
            _ => Err(PqcError::UnknownSuite),
        }
    }

    pub fn wire_id(&self) -> u8 {
        match self {
            CryptoSuite::ClassicalV1 => 0x01,
            CryptoSuite::HybridX25519MlKem768V1 => 0x02,
            CryptoSuite::MlKem768XChaCha20Poly1305V1 => 0x03,
        }
    }

    pub fn from_wire_id(id: u8) -> Result<Self, PqcError> {
        match id {
            0x01 => Ok(CryptoSuite::ClassicalV1),
            0x02 => Ok(CryptoSuite::HybridX25519MlKem768V1),
            0x03 => Ok(CryptoSuite::MlKem768XChaCha20Poly1305V1),
            _ => Err(PqcError::UnknownSuite),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PqcError {
    /// Suite id (string or wire byte) not in the registry.
    UnknownSuite,
    /// Header magic/lengths do not parse.
    BadHeader,
    /// Header names a suite this operation cannot process
    /// (e.g. unwrapping a classical pack).
    UnsupportedSuite(CryptoSuite),
    /// Recipient encapsulation key failed FIPS 203 validation.
    InvalidPublicKey,
    /// AEAD verification failed: wrong decapsulation key or
    /// tampered header/ciphertext/wrapped key.
    AuthenticationFailed,
}

impl std::fmt::Display for PqcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PqcError::UnknownSuite => write!(f, "unknown crypto suite id"),
            PqcError::BadHeader => write!(f, "malformed wrapped-key header"),
            PqcError::UnsupportedSuite(s) => {
                write!(f, "unsupported crypto suite for this operation: {}", s.as_str())
            }
            PqcError::InvalidPublicKey => {
                write!(f, "invalid ML-KEM-768 encapsulation key")
            }
            PqcError::AuthenticationFailed => {
                write!(f, "wrapped-key authentication failed (wrong key or tampered)")
            }
        }
    }
}
impl std::error::Error for PqcError {}

/// Generate a recipient keypair: returns the 64-byte
/// decapsulation seed (keep secret) and the 1184-byte
/// encapsulation key (publish freely).
pub fn generate_recipient_keypair() -> ([u8; MLKEM_SEED_LEN], [u8; MLKEM768_PUBLIC_KEY_LEN]) {
    let (dk, ek) = MlKem768::generate_keypair();
    let mut seed = [0u8; MLKEM_SEED_LEN];
    seed.copy_from_slice(&dk.to_bytes());
    let mut public = [0u8; MLKEM768_PUBLIC_KEY_LEN];
    public.copy_from_slice(&ek.to_bytes());
    (seed, public)
}

/// A pack key wrapped for one recipient, with its suite header.
///
/// Wire layout (little-endian):
/// `magic "TKPQC1" | suite u8 | ct_len u16 | mlkem_ct |
///  wrapped_len u16 | wrapped_key`
/// Total for suite 0x03: 6 + 1 + 2 + 1088 + 2 + 48 = 1147 bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WrappedPackKey {
    pub suite: CryptoSuite,
    pub mlkem_ciphertext: [u8; MLKEM768_CIPHERTEXT_LEN],
    pub wrapped_key: [u8; WRAPPED_KEY_LEN],
}

impl WrappedPackKey {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(6 + 1 + 2 + MLKEM768_CIPHERTEXT_LEN + 2 + WRAPPED_KEY_LEN);
        out.extend_from_slice(HEADER_MAGIC);
        out.push(self.suite.wire_id());
        out.extend_from_slice(&(MLKEM768_CIPHERTEXT_LEN as u16).to_le_bytes());
        out.extend_from_slice(&self.mlkem_ciphertext);
        out.extend_from_slice(&(WRAPPED_KEY_LEN as u16).to_le_bytes());
        out.extend_from_slice(&self.wrapped_key);
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, PqcError> {
        let fixed = 6 + 1 + 2 + MLKEM768_CIPHERTEXT_LEN + 2 + WRAPPED_KEY_LEN;
        if bytes.len() != fixed || &bytes[..6] != HEADER_MAGIC {
            return Err(PqcError::BadHeader);
        }
        let suite = CryptoSuite::from_wire_id(bytes[6])?;
        let ct_len = u16::from_le_bytes(bytes[7..9].try_into().unwrap()) as usize;
        let wrapped_len = u16::from_le_bytes(
            bytes[9 + MLKEM768_CIPHERTEXT_LEN..11 + MLKEM768_CIPHERTEXT_LEN]
                .try_into()
                .unwrap(),
        ) as usize;
        if ct_len != MLKEM768_CIPHERTEXT_LEN || wrapped_len != WRAPPED_KEY_LEN {
            return Err(PqcError::BadHeader);
        }
        let mut mlkem_ciphertext = [0u8; MLKEM768_CIPHERTEXT_LEN];
        mlkem_ciphertext.copy_from_slice(&bytes[9..9 + MLKEM768_CIPHERTEXT_LEN]);
        let mut wrapped_key = [0u8; WRAPPED_KEY_LEN];
        wrapped_key.copy_from_slice(&bytes[11 + MLKEM768_CIPHERTEXT_LEN..]);
        Ok(Self {
            suite,
            mlkem_ciphertext,
            wrapped_key,
        })
    }

    /// Associated data binding suite + ciphertext into the AEAD.
    fn aad(&self) -> Vec<u8> {
        let mut aad = Vec::with_capacity(HEADER_MAGIC.len() + 1 + MLKEM768_CIPHERTEXT_LEN);
        aad.extend_from_slice(HEADER_MAGIC);
        aad.push(self.suite.wire_id());
        aad.extend_from_slice(&self.mlkem_ciphertext);
        aad
    }
}

fn derive_wrap_material(shared_secret: &[u8], suite: CryptoSuite) -> ([u8; 32], [u8; 24]) {
    let hkdf = Hkdf::<Sha384>::new(Some(suite.as_str().as_bytes()), shared_secret);
    let mut key = [0u8; 32];
    hkdf.expand(b"pack-key-wrap-key", &mut key)
        .expect("32-byte HKDF-SHA-384 output is within limits");
    let mut nonce = [0u8; 24];
    hkdf.expand(b"pack-key-wrap-nonce", &mut nonce)
        .expect("24-byte HKDF-SHA-384 output is within limits");
    (key, nonce)
}

/// Wrap `pack_key` for the recipient holding the decapsulation
/// key matching `recipient_public`.
pub fn wrap_pack_key(
    recipient_public: &[u8; MLKEM768_PUBLIC_KEY_LEN],
    pack_key: &[u8; 32],
) -> Result<WrappedPackKey, PqcError> {
    let suite = CryptoSuite::MlKem768XChaCha20Poly1305V1;
    let ek = EncapsulationKey::<MlKem768>::new(&ml_kem::array::Array(*recipient_public))
    .map_err(|_| PqcError::InvalidPublicKey)?;
    let (ct, shared_secret) = ek.encapsulate();
    let mut mlkem_ciphertext = [0u8; MLKEM768_CIPHERTEXT_LEN];
    mlkem_ciphertext.copy_from_slice(&ct);
    let mut wrapped = WrappedPackKey {
        suite,
        mlkem_ciphertext,
        wrapped_key: [0u8; WRAPPED_KEY_LEN],
    };
    let (wrap_key, nonce) = derive_wrap_material(&shared_secret, suite);
    let cipher = XChaCha20Poly1305::new((&wrap_key).into());
    let ciphertext = cipher
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: pack_key,
                aad: &wrapped.aad(),
            },
        )
        .expect("XChaCha20-Poly1305 encryption of 32 bytes cannot fail");
    wrapped.wrapped_key.copy_from_slice(&ciphertext);
    Ok(wrapped)
}

/// Unwrap a pack key with the recipient's decapsulation seed.
/// A wrong seed yields [`PqcError::AuthenticationFailed`]
/// (ML-KEM implicit rejection derives a wrong shared secret, so
/// the AEAD tag check is what fails — by design).
pub fn unwrap_pack_key(
    recipient_seed: &[u8; MLKEM_SEED_LEN],
    wrapped: &WrappedPackKey,
) -> Result<[u8; 32], PqcError> {
    if wrapped.suite != CryptoSuite::MlKem768XChaCha20Poly1305V1 {
        return Err(PqcError::UnsupportedSuite(wrapped.suite));
    }
    let dk = ml_kem::DecapsulationKey::<MlKem768>::from_seed(
        ml_kem::array::Array(*recipient_seed),
    );
    let shared_secret = dk.decapsulate(&ml_kem::array::Array(wrapped.mlkem_ciphertext));
    let (wrap_key, nonce) = derive_wrap_material(&shared_secret, wrapped.suite);
    let cipher = XChaCha20Poly1305::new((&wrap_key).into());
    let plaintext = cipher
        .decrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: &wrapped.wrapped_key,
                aad: &wrapped.aad(),
            },
        )
        .map_err(|_| PqcError::AuthenticationFailed)?;
    let mut pack_key = [0u8; 32];
    pack_key.copy_from_slice(&plaintext);
    Ok(pack_key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suite_registry_roundtrip_and_unknown_rejected() {
        for suite in [
            CryptoSuite::ClassicalV1,
            CryptoSuite::HybridX25519MlKem768V1,
            CryptoSuite::MlKem768XChaCha20Poly1305V1,
        ] {
            assert_eq!(CryptoSuite::from_str_id(suite.as_str()).unwrap(), suite);
            assert_eq!(CryptoSuite::from_wire_id(suite.wire_id()).unwrap(), suite);
        }
        assert_eq!(
            CryptoSuite::from_str_id("v9_rot13"),
            Err(PqcError::UnknownSuite)
        );
        assert_eq!(CryptoSuite::from_wire_id(0x7f), Err(PqcError::UnknownSuite));
    }

    #[test]
    fn wrap_unwrap_roundtrip_and_header_codec() {
        let (seed, public) = generate_recipient_keypair();
        assert_eq!(public.len(), 1184);
        let pack_key = [42u8; 32];
        let wrapped = wrap_pack_key(&public, &pack_key).unwrap();
        assert_eq!(wrapped.suite, CryptoSuite::MlKem768XChaCha20Poly1305V1);
        assert_eq!(wrapped.mlkem_ciphertext.len(), 1088);
        let encoded = wrapped.encode();
        assert_eq!(encoded.len(), 6 + 1 + 2 + 1088 + 2 + 48);
        let decoded = WrappedPackKey::decode(&encoded).unwrap();
        assert_eq!(decoded, wrapped);
        assert_eq!(unwrap_pack_key(&seed, &decoded).unwrap(), pack_key);
        // Fresh encapsulation each time: same key wraps differently.
        let again = wrap_pack_key(&public, &pack_key).unwrap();
        assert_ne!(again.encode(), encoded);
    }

    #[test]
    fn wrong_key_and_tampering_fail() {
        let (_seed, public) = generate_recipient_keypair();
        let (stranger_seed, _) = generate_recipient_keypair();
        let wrapped = wrap_pack_key(&public, &[1u8; 32]).unwrap();
        assert_eq!(
            unwrap_pack_key(&stranger_seed, &wrapped),
            Err(PqcError::AuthenticationFailed)
        );
        let mut tampered = wrapped.clone();
        tampered.wrapped_key[0] ^= 1;
        let (seed, public2) = generate_recipient_keypair();
        let wrapped2 = wrap_pack_key(&public2, &[1u8; 32]).unwrap();
        let mut tampered_ct = wrapped2.clone();
        tampered_ct.mlkem_ciphertext[0] ^= 1;
        assert_eq!(
            unwrap_pack_key(&seed, &tampered_ct),
            Err(PqcError::AuthenticationFailed)
        );
        let _ = tampered;
    }

    #[test]
    fn classical_and_unknown_suite_headers_rejected() {
        let (seed, public) = generate_recipient_keypair();
        let mut wrapped = wrap_pack_key(&public, &[2u8; 32]).unwrap();
        wrapped.suite = CryptoSuite::ClassicalV1;
        assert_eq!(
            unwrap_pack_key(&seed, &wrapped),
            Err(PqcError::UnsupportedSuite(CryptoSuite::ClassicalV1))
        );
        let mut encoded = wrap_pack_key(&public, &[2u8; 32]).unwrap().encode();
        encoded[6] = 0x7f;
        assert_eq!(WrappedPackKey::decode(&encoded), Err(PqcError::UnknownSuite));
        encoded[6] = 0x03;
        encoded[0] = b'X';
        assert_eq!(WrappedPackKey::decode(&encoded), Err(PqcError::BadHeader));
    }
}
