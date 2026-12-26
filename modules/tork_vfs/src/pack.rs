//! Encrypted pack container: many files in one blob, each file
//! ChaCha20-encrypted under its own nonce and authenticated with
//! HMAC-SHA256 over (name, nonce, ciphertext) — encrypt-then-MAC.
//!
//! Layout (little-endian):
//!   magic "TORKVFS1" | u32 file_count
//!   per file: u16 name_len | name | u64 cipher_len |
//!             12-byte nonce | ciphertext | 32-byte HMAC tag
//!
//! File names are stored in plaintext (directory listing without
//! the key); contents are not. Nonces are derived from a caller
//! supplied seed + file index: the caller MUST use a fresh seed
//! (or key) for every pack, or keystreams repeat.

use crate::chacha20;
use crate::hmac::{hmac_sha256, tags_equal};

pub const MAGIC: &[u8; 8] = b"TORKVFS1";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VfsError {
    BadMagic,
    Truncated,
    BadName,
    /// HMAC mismatch: wrong key or tampered data.
    AuthenticationFailed(String),
    NotFound(String),
}

impl std::fmt::Display for VfsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VfsError::BadMagic => write!(f, "not a TorkEngine VFS pack"),
            VfsError::Truncated => write!(f, "pack is truncated"),
            VfsError::BadName => write!(f, "invalid file name in pack"),
            VfsError::AuthenticationFailed(n) => {
                write!(f, "authentication failed for '{n}' (wrong key or tampered)")
            }
            VfsError::NotFound(n) => write!(f, "file '{n}' not in pack"),
        }
    }
}
impl std::error::Error for VfsError {}

fn nonce_for(seed: u64, index: u32) -> [u8; 12] {
    let mut nonce = [0u8; 12];
    nonce[..8].copy_from_slice(&seed.to_le_bytes());
    nonce[8..].copy_from_slice(&index.to_le_bytes());
    nonce
}

/// Pack files into an encrypted container.
pub fn pack(files: &[(&str, &[u8])], key: &[u8; 32], nonce_seed: u64) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&(files.len() as u32).to_le_bytes());
    for (i, (name, data)) in files.iter().enumerate() {
        let nonce = nonce_for(nonce_seed, i as u32);
        let ciphertext = chacha20::encrypt(key, &nonce, data);
        let tag = hmac_sha256(key, &[name.as_bytes(), &nonce, &ciphertext]);
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&(ciphertext.len() as u64).to_le_bytes());
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&ciphertext);
        out.extend_from_slice(&tag);
    }
    out
}

struct Entry<'a> {
    name: &'a str,
    nonce: &'a [u8],
    ciphertext: &'a [u8],
    tag: &'a [u8],
}

fn parse(pack: &[u8]) -> Result<Vec<Entry<'_>>, VfsError> {
    if pack.len() < 12 || &pack[..8] != MAGIC {
        return Err(VfsError::BadMagic);
    }
    let count = u32::from_le_bytes(pack[8..12].try_into().unwrap()) as usize;
    let mut pos = 12usize;
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        let need = |pos: usize, n: usize| -> Result<(), VfsError> {
            if pos + n > pack.len() {
                Err(VfsError::Truncated)
            } else {
                Ok(())
            }
        };
        need(pos, 2)?;
        let name_len = u16::from_le_bytes(pack[pos..pos + 2].try_into().unwrap()) as usize;
        pos += 2;
        need(pos, name_len + 8)?;
        let name = std::str::from_utf8(&pack[pos..pos + name_len]).map_err(|_| VfsError::BadName)?;
        pos += name_len;
        let cipher_len = u64::from_le_bytes(pack[pos..pos + 8].try_into().unwrap()) as usize;
        pos += 8;
        need(pos, 12 + cipher_len + 32)?;
        let nonce = &pack[pos..pos + 12];
        pos += 12;
        let ciphertext = &pack[pos..pos + cipher_len];
        pos += cipher_len;
        let tag = &pack[pos..pos + 32];
        pos += 32;
        entries.push(Entry { name, nonce, ciphertext, tag });
    }
    Ok(entries)
}

/// List file names without decrypting.
pub fn list(pack: &[u8]) -> Result<Vec<String>, VfsError> {
    Ok(parse(pack)?.iter().map(|e| e.name.to_string()).collect())
}

/// Read and decrypt one file, verifying its HMAC first.
pub fn read(pack: &[u8], key: &[u8; 32], name: &str) -> Result<Vec<u8>, VfsError> {
    let entries = parse(pack)?;
    let entry = entries
        .iter()
        .find(|e| e.name == name)
        .ok_or_else(|| VfsError::NotFound(name.to_string()))?;
    let expected = hmac_sha256(key, &[entry.name.as_bytes(), entry.nonce, entry.ciphertext]);
    let mut tag = [0u8; 32];
    tag.copy_from_slice(entry.tag);
    if !tags_equal(&expected, &tag) {
        return Err(VfsError::AuthenticationFailed(name.to_string()));
    }
    let mut nonce = [0u8; 12];
    nonce.copy_from_slice(entry.nonce);
    Ok(chacha20::decrypt(key, &nonce, entry.ciphertext))
}

/// Read every file (fails on the first authentication error).
pub fn unpack_all(pack: &[u8], key: &[u8; 32]) -> Result<Vec<(String, Vec<u8>)>, VfsError> {
    let names = list(pack)?;
    let mut out = Vec::with_capacity(names.len());
    for name in names {
        let data = read(pack, key, &name)?;
        out.push((name, data));
    }
    Ok(out)
}
