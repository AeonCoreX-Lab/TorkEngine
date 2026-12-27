//! tork_vfs — encrypted virtual file system + delta patcher.
//!
//! Own implementations, zero dependencies: ChaCha20 (RFC 8439),
//! SHA-256 (FIPS 180-4), HMAC-SHA256 (RFC 2104), an encrypted pack
//! container (per-file nonce, encrypt-then-MAC), and a block-match
//! binary delta patcher with exact round-trip. Key management
//! (`key`): OS-random key generation, n-of-n XOR key splitting,
//! obfuscated share encoding and build-time share emission for
//! embedding in an exported binary. Splitting/encoding is
//! obfuscation, not secrecy against an attacker who has the
//! binary; a fresh nonce seed per pack is still required.
//!
//! Honest limits: this cryptography is NOT audited. The algorithms
//! match published test vectors, but there is no side-channel
//! hardening beyond constant-time tag comparison, no key derivation,
//! file names are plaintext, and
//! the same key is used for encryption and HMAC. Treat packs as
//! obfuscation-plus-integrity for game assets, not as protection
//! for real secrets.

pub mod chacha20;
pub mod key;
pub mod delta;
pub mod hmac;
pub mod pack;
pub mod sha256;
#[cfg(feature = "pqc")]
pub mod pqc;

pub use delta::{apply as apply_patch, decode as decode_patch, diff, encode as encode_patch, DeltaError, Op, Patch};
pub use hmac::hmac_sha256;
pub use key::{generate_key, reconstruct_from_encoded, split_key, KeyError, KeyShare};
pub use pack::{list, pack, read, unpack_all, VfsError};
pub use sha256::{hash as sha256, Sha256};
