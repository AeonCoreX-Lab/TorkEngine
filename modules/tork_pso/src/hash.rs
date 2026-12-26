//! Stable hashing: FNV-1a 64-bit over the canonical descriptor encoding,
//! plus CRC-32 (IEEE) for manifest integrity.
//!
//! FNV-1a is specified by fixed constants and processes bytes in order,
//! so the same descriptor yields the same key on every platform, run and
//! compiler version — unlike `std`'s `DefaultHasher`, whose output is
//! explicitly not guaranteed stable. It is a cache key, not a
//! cryptographic hash; the cache also stores the full descriptor and
//! verifies equality on lookup, so a collision degrades to a miss, never
//! to returning the wrong pipeline.

/// FNV-1a 64-bit hash of `bytes`.
pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut h = OFFSET;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(PRIME);
    }
    // SplitMix64 finaliser: spreads entropy into the low bits, which
    // FNV leaves comparatively weak and which hash-table bucketing uses.
    h ^= h >> 30;
    h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^= h >> 31;
    h
}

/// CRC-32 (IEEE 802.3, reflected) of `bytes`.
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, slot) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        *slot = c;
    }
    let mut crc = 0xffff_ffffu32;
    for &b in bytes {
        crc = table[((crc ^ b as u32) & 0xff) as usize] ^ (crc >> 8);
    }
    crc ^ 0xffff_ffff
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_known_vector() {
        // Standard check value for CRC-32/ISO-HDLC.
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn fnv_is_deterministic_and_sensitive() {
        assert_eq!(fnv1a_64(b"pipeline"), fnv1a_64(b"pipeline"));
        assert_ne!(fnv1a_64(b"pipeline"), fnv1a_64(b"pipelinf"));
    }
}
