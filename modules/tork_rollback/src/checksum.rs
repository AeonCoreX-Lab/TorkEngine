//! FNV-1a 64-bit checksum over state blobs. Chosen for speed and
//! determinism across platforms; it detects divergence/corruption,
//! it is not cryptographic and must not be trusted against an
//! adversary crafting collisions.

pub type Checksum = u64;

const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const PRIME: u64 = 0x0000_0100_0000_01b3;

pub fn checksum_bytes(bytes: &[u8]) -> Checksum {
    let mut hash = OFFSET;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(PRIME);
    }
    // Mix in length so trailing-zero truncation is visible.
    hash ^= bytes.len() as u64;
    hash.wrapping_mul(PRIME)
}
