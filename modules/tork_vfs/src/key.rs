//! Key management for VFS packs: generation, n-of-n XOR key
//! splitting, obfuscated share encoding, and build-time share
//! emission for embedding in an exported game binary.
//!
//! Model: at export time the exporter generates one random
//! 256-bit pack key, splits it into `n` XOR shares (every share
//! is required — n-of-n, no threshold), obfuscation-encodes each
//! share, and embeds the encoded shares in the shipped binary
//! (see [`emit_rust_shares`]). At runtime the game decodes and
//! XORs the shares back into the pack key and hands it to
//! [`crate::pack`]. No single embedded constant is the key, and
//! a plain string/hex scan of the binary does not reveal it.
//!
//! Honest limits — read before relying on this:
//! - This is **obfuscation, not secrecy**. Anyone who controls
//!   the shipped binary can run it, patch it, or read the
//!   reconstructed key out of memory. Splitting + encoding only
//!   raises the cost of casual extraction (no single key constant
//!   to grep for). It does not protect assets from a determined
//!   attacker with the binary, and it is not DRM.
//! - XOR splitting is information-theoretically hiding only
//!   while at least one share stays secret. When all shares ship
//!   in the same binary, that property is gone; the split is a
//!   scattering/obfuscation measure, nothing more.
//! - The share encoding mask is derived from a caller-supplied
//!   salt that also ships in the binary. It is a scrambling
//!   layer, not encryption with a secret.
//! - Key generation reads the OS CSPRNG via `/dev/urandom`
//!   (Linux, Android, macOS, BSDs). There is deliberately **no**
//!   time/pid-based fallback: a predictable key is worse than an
//!   error. On platforms without `/dev/urandom` (notably
//!   Windows) [`generate_key`] returns an error and the exporter
//!   must supply key bytes from the platform CSPRNG itself
//!   (e.g. BCryptGenRandom) via its own platform layer.
//! - Shares and keys are wiped on drop / on request on a
//!   best-effort basis; the compiler may keep copies in
//!   registers or stack slots, so this is hygiene, not a proof.
//!
//! References: XOR secret sharing is the n-of-n special case of
//! Shamir's scheme (A. Shamir, "How to Share a Secret", CACM
//! 1979); the pack encryption/MAC this feeds is ChaCha20
//! (RFC 8439) + HMAC-SHA256 (RFC 2104) in [`crate::pack`]. Own
//! implementation, zero dependencies.

use crate::pack::{self, VfsError};
use std::fmt;
use std::io::Read as _;

/// Pack key length in bytes (256-bit).
pub const KEY_LEN: usize = 32;
/// Maximum number of shares a key may be split into. Scattering
/// beyond a handful of shares adds no real cost to an attacker;
/// the cap keeps encoded-share handling simple and bounded.
pub const MAX_SHARES: u8 = 16;

const SHARE_MAGIC: &[u8; 4] = b"TKS1";
/// Encoded share length: magic(4) + index(1) + total(1) +
/// encoded key bytes(32) + checksum(1).
pub const ENCODED_SHARE_LEN: usize = 4 + 1 + 1 + KEY_LEN + 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyError {
    /// Share count outside `2..=MAX_SHARES`.
    InvalidShareCount(u8),
    /// Fewer shares supplied than the split total (n-of-n: every
    /// share is required).
    MissingShares { expected: u8, got: usize },
    /// Same share index supplied twice.
    DuplicateShare(u8),
    /// Shares disagree about the split total, or an index is out
    /// of range for the total.
    MismatchedShares,
    /// Encoded share has the wrong length or magic.
    BadEncoding,
    /// Encoded share checksum mismatch (corrupt or wrong salt
    /// does not change the checksum; this catches corruption,
    /// not tampering by someone who can recompute it).
    ChecksumMismatch,
}

impl fmt::Display for KeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KeyError::InvalidShareCount(n) => {
                write!(f, "share count {n} outside 2..={MAX_SHARES}")
            }
            KeyError::MissingShares { expected, got } => {
                write!(f, "key split needs all {expected} shares, got {got}")
            }
            KeyError::DuplicateShare(i) => write!(f, "duplicate key share index {i}"),
            KeyError::MismatchedShares => {
                write!(f, "key shares do not belong to one split")
            }
            KeyError::BadEncoding => write!(f, "not an encoded TorkEngine key share"),
            KeyError::ChecksumMismatch => write!(f, "encoded key share is corrupt"),
        }
    }
}
impl std::error::Error for KeyError {}

/// One XOR share of a pack key. All shares of a split are
/// required to reconstruct the key.
#[derive(Clone, PartialEq, Eq)]
pub struct KeyShare {
    index: u8,
    total: u8,
    bytes: [u8; KEY_LEN],
}

impl KeyShare {
    pub fn new(index: u8, total: u8, bytes: [u8; KEY_LEN]) -> Result<Self, KeyError> {
        if !(2..=MAX_SHARES).contains(&total) {
            return Err(KeyError::InvalidShareCount(total));
        }
        if index >= total {
            return Err(KeyError::MismatchedShares);
        }
        Ok(Self { index, total, bytes })
    }

    pub fn index(&self) -> u8 {
        self.index
    }

    pub fn total(&self) -> u8 {
        self.total
    }

    /// Raw share bytes. Handle like key material.
    pub fn bytes(&self) -> &[u8; KEY_LEN] {
        &self.bytes
    }

    /// Best-effort wipe of the share bytes.
    pub fn wipe(&mut self) {
        wipe(&mut self.bytes);
    }
}

impl fmt::Debug for KeyShare {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never print share bytes: logs must not leak key material.
        write!(f, "KeyShare {{ index: {}, total: {}, bytes: <redacted> }}", self.index, self.total)
    }
}

impl Drop for KeyShare {
    fn drop(&mut self) {
        self.wipe();
    }
}

/// Best-effort wipe of a byte buffer (volatile writes so the
/// compiler does not optimise them away).
pub fn wipe(buf: &mut [u8]) {
    for b in buf.iter_mut() {
        // SAFETY: b is a valid, aligned, writable u8 reference.
        unsafe { std::ptr::write_volatile(b, 0) };
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}

/// Wipe a reconstructed pack key after use.
pub fn wipe_key(key: &mut [u8; KEY_LEN]) {
    wipe(key);
}

/// Fill `buf` from the OS CSPRNG (`/dev/urandom`).
///
/// Works on Linux, Android, macOS and the BSDs. On platforms
/// without `/dev/urandom` (notably Windows) this returns an
/// error — there is intentionally no predictable fallback; the
/// caller must use the platform CSPRNG there.
pub fn fill_os_random(buf: &mut [u8]) -> std::io::Result<()> {
    let mut f = std::fs::File::open("/dev/urandom").map_err(|e| {
        std::io::Error::new(
            e.kind(),
            format!(
                "OS CSPRNG unavailable via /dev/urandom ({e}); \
                 supply key bytes from the platform CSPRNG instead"
            ),
        )
    })?;
    f.read_exact(buf)
}

/// Generate a fresh random 256-bit pack key from the OS CSPRNG.
/// Export-time helper: generate once per exported game build,
/// pack assets with it, embed only the split shares.
pub fn generate_key() -> std::io::Result<[u8; KEY_LEN]> {
    let mut key = [0u8; KEY_LEN];
    fill_os_random(&mut key)?;
    Ok(key)
}

/// Split `key` into `n` XOR shares using OS randomness for the
/// first `n - 1` shares; the last share makes the XOR of all
/// shares equal the key. n-of-n: every share is required.
pub fn split_key(key: &[u8; KEY_LEN], n: u8) -> std::io::Result<Vec<KeyShare>> {
    if !(2..=MAX_SHARES).contains(&n) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            KeyError::InvalidShareCount(n).to_string(),
        ));
    }
    let mut random = vec![[0u8; KEY_LEN]; (n - 1) as usize];
    for share in random.iter_mut() {
        fill_os_random(share)?;
    }
    split_key_with_random(key, &random).map_err(|e| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, e.to_string())
    })
}

/// Deterministic split given caller-supplied random share bytes:
/// `random.len() + 1` shares total. The exporter uses this when
/// it wants reproducible builds from a recorded seed stream, and
/// tests use it for fixed vectors. `random` bytes must come from
/// a CSPRNG in real exports — predictable shares make the last
/// share (and thus the key) predictable to anyone who sees it.
pub fn split_key_with_random(
    key: &[u8; KEY_LEN],
    random: &[[u8; KEY_LEN]],
) -> Result<Vec<KeyShare>, KeyError> {
    let total = random.len() + 1;
    if total < 2 || total > MAX_SHARES as usize {
        return Err(KeyError::InvalidShareCount(total.min(255) as u8));
    }
    let total = total as u8;
    let mut last = *key;
    let mut shares = Vec::with_capacity(total as usize);
    for (i, r) in random.iter().enumerate() {
        for j in 0..KEY_LEN {
            last[j] ^= r[j];
        }
        shares.push(KeyShare { index: i as u8, total, bytes: *r });
    }
    shares.push(KeyShare { index: total - 1, total, bytes: last });
    Ok(shares)
}

/// Reconstruct the pack key from all shares of a split (any
/// order). Missing, duplicated or mismatched shares are errors,
/// never a silently wrong key. A share with corrupted *bytes*
/// cannot be detected here — it yields a wrong key, which the
/// pack HMAC then rejects (see the wrong-share test).
pub fn reconstruct_key(shares: &[KeyShare]) -> Result<[u8; KEY_LEN], KeyError> {
    let Some(first) = shares.first() else {
        return Err(KeyError::MissingShares { expected: 0, got: 0 });
    };
    let total = first.total;
    if shares.len() != total as usize {
        return Err(KeyError::MissingShares { expected: total, got: shares.len() });
    }
    let mut seen = [false; MAX_SHARES as usize];
    let mut key = [0u8; KEY_LEN];
    for share in shares {
        if share.total != total || share.index >= total {
            return Err(KeyError::MismatchedShares);
        }
        if seen[share.index as usize] {
            return Err(KeyError::DuplicateShare(share.index));
        }
        seen[share.index as usize] = true;
        for j in 0..KEY_LEN {
            key[j] ^= share.bytes[j];
        }
    }
    Ok(key)
}

/// Obfuscation mask stream for one share: FNV-1a over
/// (salt, index, total) seeding a xorshift64* generator. This
/// scrambles the embedded bytes so no share appears verbatim in
/// the binary; it is not encryption (the salt ships too).
fn mask_stream(salt: &[u8], index: u8, total: u8) -> [u8; KEY_LEN] {
    let mut state: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |b: u8| {
        state ^= b as u64;
        state = state.wrapping_mul(0x0000_0100_0000_01b3);
    };
    for &b in salt {
        mix(b);
    }
    mix(index);
    mix(total);
    if state == 0 {
        state = 0x9e37_79b9_7f4a_7c15;
    }
    let mut out = [0u8; KEY_LEN];
    for chunk in out.chunks_mut(8) {
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        let word = state.wrapping_mul(0x2545_f491_4f6c_dd1d).to_le_bytes();
        chunk.copy_from_slice(&word[..chunk.len()]);
    }
    out
}

/// Encode one share for embedding: magic + index + total +
/// scrambled bytes (rotate-then-XOR with the salt mask) +
/// checksum. Decoding needs the same salt.
pub fn encode_share(share: &KeyShare, salt: &[u8]) -> Vec<u8> {
    let mask = mask_stream(salt, share.index, share.total);
    let mut out = Vec::with_capacity(ENCODED_SHARE_LEN);
    out.extend_from_slice(SHARE_MAGIC);
    out.push(share.index);
    out.push(share.total);
    for i in 0..KEY_LEN {
        let rotated = share.bytes[i].rotate_left(((i % 7) + 1) as u32);
        out.push(rotated ^ mask[i]);
    }
    let checksum = out.iter().fold(0xa5u8, |acc, b| acc ^ b);
    out.push(checksum);
    out
}

/// Decode an embedded share produced by [`encode_share`].
pub fn decode_share(encoded: &[u8], salt: &[u8]) -> Result<KeyShare, KeyError> {
    if encoded.len() != ENCODED_SHARE_LEN || &encoded[..4] != SHARE_MAGIC {
        return Err(KeyError::BadEncoding);
    }
    let checksum = encoded[..ENCODED_SHARE_LEN - 1].iter().fold(0xa5u8, |acc, b| acc ^ b);
    if checksum != encoded[ENCODED_SHARE_LEN - 1] {
        return Err(KeyError::ChecksumMismatch);
    }
    let (index, total) = (encoded[4], encoded[5]);
    let mask = mask_stream(salt, index, total);
    let mut bytes = [0u8; KEY_LEN];
    for i in 0..KEY_LEN {
        let rotated = encoded[6 + i] ^ mask[i];
        bytes[i] = rotated.rotate_right(((i % 7) + 1) as u32);
    }
    KeyShare::new(index, total, bytes)
}

/// Decode all embedded shares and reconstruct the pack key.
pub fn reconstruct_from_encoded(
    encoded_shares: &[&[u8]],
    salt: &[u8],
) -> Result<[u8; KEY_LEN], KeyError> {
    let mut shares = Vec::with_capacity(encoded_shares.len());
    for encoded in encoded_shares {
        shares.push(decode_share(encoded, salt)?);
    }
    reconstruct_key(&shares)
}

/// Emit Rust source embedding the encoded shares + salt, for the
/// exporter to write into the game crate at build time
/// (`include!` it, then call [`reconstruct_from_encoded`] with
/// `TORK_VFS_ENCODED_SHARES` and `TORK_VFS_KEY_SALT`).
///
/// The generated constants are obfuscated shares, not the key —
/// but see the module docs: this raises extraction cost, it does
/// not make the key secret from someone holding the binary.
pub fn emit_rust_shares(shares: &[KeyShare], salt: &[u8]) -> String {
    fn byte_list(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("0x{b:02x}")).collect::<Vec<_>>().join(", ")
    }
    let mut out = String::new();
    out.push_str(
        "// Generated by tork_vfs::key::emit_rust_shares at export time.\n\
         // Obfuscated XOR key shares (n-of-n): no single constant is the\n\
         // pack key. Obfuscation only — see tork_vfs::key module docs.\n",
    );
    out.push_str(&format!(
        "pub const TORK_VFS_KEY_SALT: &[u8] = &[{}];\n",
        byte_list(salt)
    ));
    for share in shares {
        out.push_str(&format!(
            "pub const TORK_VFS_SHARE_{}: &[u8] = &[{}];\n",
            share.index,
            byte_list(&encode_share(share, salt))
        ));
    }
    let names: Vec<String> =
        shares.iter().map(|s| format!("TORK_VFS_SHARE_{}", s.index)).collect();
    out.push_str(&format!(
        "pub const TORK_VFS_ENCODED_SHARES: &[&[u8]] = &[{}];\n",
        names.join(", ")
    ));
    out
}

/// Error from the share-based pack helpers: either the shares do
/// not reconstruct, or the pack itself rejects the key/data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SharePackError {
    Key(KeyError),
    Vfs(VfsError),
}

impl fmt::Display for SharePackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SharePackError::Key(e) => write!(f, "{e}"),
            SharePackError::Vfs(e) => write!(f, "{e}"),
        }
    }
}
impl std::error::Error for SharePackError {}
impl From<KeyError> for SharePackError {
    fn from(e: KeyError) -> Self {
        SharePackError::Key(e)
    }
}
impl From<VfsError> for SharePackError {
    fn from(e: VfsError) -> Self {
        SharePackError::Vfs(e)
    }
}

/// Pack files under the key reconstructed from `shares`.
pub fn pack_with_shares(
    files: &[(&str, &[u8])],
    shares: &[KeyShare],
    nonce_seed: u64,
) -> Result<Vec<u8>, SharePackError> {
    let mut key = reconstruct_key(shares)?;
    let packed = pack::pack(files, &key, nonce_seed);
    wipe_key(&mut key);
    Ok(packed)
}

/// Read one file from a pack using the key reconstructed from
/// `shares`. A wrong/corrupted share reconstructs a wrong key
/// and the pack HMAC rejects it as
/// [`VfsError::AuthenticationFailed`].
pub fn read_with_shares(
    packed: &[u8],
    shares: &[KeyShare],
    name: &str,
) -> Result<Vec<u8>, SharePackError> {
    let mut key = reconstruct_key(shares)?;
    let result = pack::read(packed, &key, name).map_err(SharePackError::from);
    wipe_key(&mut key);
    result
}

/// Read every file from a pack using the key reconstructed from
/// `shares`.
pub fn unpack_all_with_shares(
    packed: &[u8],
    shares: &[KeyShare],
) -> Result<Vec<(String, Vec<u8>)>, SharePackError> {
    let mut key = reconstruct_key(shares)?;
    let result = pack::unpack_all(packed, &key).map_err(SharePackError::from);
    wipe_key(&mut key);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_key() -> [u8; KEY_LEN] {
        let mut key = [0u8; KEY_LEN];
        for (i, b) in key.iter_mut().enumerate() {
            *b = (i as u8).wrapping_mul(37).wrapping_add(11);
        }
        key
    }

    fn deterministic_shares(key: &[u8; KEY_LEN], n: usize) -> Vec<KeyShare> {
        let random: Vec<[u8; KEY_LEN]> = (0..n - 1)
            .map(|s| {
                let mut share = [0u8; KEY_LEN];
                for (i, b) in share.iter_mut().enumerate() {
                    *b = ((s + 1) as u8).wrapping_mul(61).wrapping_add((i as u8).wrapping_mul(13));
                }
                share
            })
            .collect();
        split_key_with_random(key, &random).unwrap()
    }

    #[test]
    fn split_reconstruct_round_trip_any_order() {
        let key = test_key();
        for n in [2usize, 3, 5, 16] {
            let mut shares = deterministic_shares(&key, n);
            assert_eq!(reconstruct_key(&shares).unwrap(), key);
            shares.reverse();
            assert_eq!(reconstruct_key(&shares).unwrap(), key);
            // No single share equals the key.
            assert!(shares.iter().all(|s| s.bytes() != &key));
        }
    }

    #[test]
    fn missing_duplicate_mismatched_shares_rejected() {
        let key = test_key();
        let shares = deterministic_shares(&key, 4);
        assert_eq!(
            reconstruct_key(&shares[..3]),
            Err(KeyError::MissingShares { expected: 4, got: 3 })
        );
        let mut dup = shares.clone();
        dup[3] = shares[0].clone();
        assert_eq!(reconstruct_key(&dup), Err(KeyError::DuplicateShare(0)));
        let other = deterministic_shares(&key, 3);
        let mut mixed = shares.clone();
        mixed[3] = other[2].clone();
        assert_eq!(reconstruct_key(&mixed), Err(KeyError::MismatchedShares));
        assert!(matches!(
            split_key_with_random(&key, &[]),
            Err(KeyError::InvalidShareCount(1))
        ));
    }

    #[test]
    fn encoded_shares_round_trip_and_hide_bytes() {
        let key = test_key();
        let shares = deterministic_shares(&key, 3);
        let salt = b"zoo-sim-export-salt";
        let encoded: Vec<Vec<u8>> = shares.iter().map(|s| encode_share(s, salt)).collect();
        for (share, enc) in shares.iter().zip(&encoded) {
            assert_eq!(enc.len(), ENCODED_SHARE_LEN);
            // Raw share bytes do not appear in the encoding.
            assert!(!enc.windows(8).any(|w| w == &share.bytes()[..8]));
            assert_eq!(&decode_share(enc, salt).unwrap(), share);
        }
        let refs: Vec<&[u8]> = encoded.iter().map(|e| e.as_slice()).collect();
        assert_eq!(reconstruct_from_encoded(&refs, salt).unwrap(), key);
        // Wrong salt decodes to a wrong key (not an error): the
        // pack MAC is what catches it end to end.
        assert_ne!(reconstruct_from_encoded(&refs, b"wrong-salt").unwrap(), key);
        // Corruption is caught by the checksum; bad magic too.
        let mut corrupt = encoded[0].clone();
        corrupt[10] ^= 0xff;
        assert_eq!(decode_share(&corrupt, salt), Err(KeyError::ChecksumMismatch));
        assert_eq!(decode_share(b"junk", salt), Err(KeyError::BadEncoding));
    }

    #[test]
    fn pack_unpack_with_split_shares_end_to_end() {
        let key = test_key();
        let shares = deterministic_shares(&key, 4);
        let files: Vec<(&str, &[u8])> = vec![
            ("scenes/savanna.tork", b"scene-bytes-here"),
            ("audio/theme.ogg", &[9u8; 512]),
        ];
        let packed = pack_with_shares(&files, &shares, 777).unwrap();
        assert_eq!(
            read_with_shares(&packed, &shares, "scenes/savanna.tork").unwrap(),
            b"scene-bytes-here"
        );
        let all = unpack_all_with_shares(&packed, &shares).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[1].1, vec![9u8; 512]);
    }

    #[test]
    fn wrong_share_fails_pack_mac() {
        let key = test_key();
        let shares = deterministic_shares(&key, 3);
        let packed =
            pack_with_shares(&[("a.txt", b"secret data here")], &shares, 9).unwrap();
        // Flip one byte in one share: reconstruction succeeds but
        // yields a wrong key, and the pack HMAC must reject it.
        let mut bad = shares.clone();
        let mut bytes = *bad[1].bytes();
        bytes[0] ^= 0x01;
        bad[1] = KeyShare::new(1, 3, bytes).unwrap();
        assert_ne!(reconstruct_key(&bad).unwrap(), key);
        assert!(matches!(
            read_with_shares(&packed, &bad, "a.txt"),
            Err(SharePackError::Vfs(VfsError::AuthenticationFailed(_)))
        ));
    }

    #[test]
    fn generated_key_and_random_split() {
        // OS CSPRNG path (Linux/Android/macOS/BSD). Two generated
        // keys colliding would mean the RNG is broken.
        let a = generate_key().unwrap();
        let b = generate_key().unwrap();
        assert_ne!(a, b);
        let shares = split_key(&a, 3).unwrap();
        assert_eq!(reconstruct_key(&shares).unwrap(), a);
        assert!(split_key(&a, 1).is_err());
        assert!(split_key(&a, MAX_SHARES + 1).is_err());
    }

    #[test]
    fn emit_rust_shares_shape() {
        let key = test_key();
        let shares = deterministic_shares(&key, 3);
        let src = emit_rust_shares(&shares, b"salt1234");
        assert!(src.contains("pub const TORK_VFS_KEY_SALT"));
        assert!(src.contains("pub const TORK_VFS_SHARE_0"));
        assert!(src.contains("pub const TORK_VFS_SHARE_2"));
        assert!(src.contains("TORK_VFS_ENCODED_SHARES: &[&[u8]]"));
        // The key itself is not in the emitted source as hex bytes.
        let key_hex: Vec<String> = key.iter().map(|b| format!("0x{b:02x}")).collect();
        assert!(!src.contains(&key_hex.join(", ")));
    }
}
