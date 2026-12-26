//! Disk-cache manifest: the set of pipelines a previous run compiled,
//! serialised with a format version, the engine and driver versions it
//! was written under, and a CRC-32 over the whole payload.
//!
//! On startup the manifest is validated (magic, version, checksum) and
//! checked against the current engine/driver versions. A driver update
//! invalidates every cached pipeline on real platforms, so a mismatch
//! discards the manifest instead of trusting stale entries. Seeded
//! entries tell the pre-warm queue exactly what to recompile first.
//!
//! Layout (all integers little-endian):
//! `magic "TPS0" | format_version u32 | engine_version str |
//!  driver_version str | entry_count u32 |
//!  entries { key u64, descriptor_len u32, descriptor bytes } |
//!  crc32 u32` where a `str` is `len u32 + utf8 bytes` and the CRC
//! covers everything before it.

use crate::cache::PsoCache;
use crate::descriptor::{PsoDescriptor, PsoKey};
use crate::error::{PsoError, Result};
use crate::hash::crc32;

/// Current manifest format version.
pub const MANIFEST_VERSION: u32 = 1;
const MAGIC: &[u8; 4] = b"TPS0";
const MAX_ENTRIES: u32 = 1_000_000;
const MAX_STRING: u32 = 4096;
const MAX_DESCRIPTOR: u32 = 1 << 20;

/// A parsed disk-cache manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    pub engine_version: String,
    pub driver_version: String,
    pub descriptors: Vec<PsoDescriptor>,
}

impl Manifest {
    /// Build a manifest from everything currently in `cache`
    /// (deterministic order: sorted by key).
    pub fn from_cache(cache: &PsoCache, engine_version: &str, driver_version: &str) -> Self {
        Self {
            engine_version: engine_version.to_string(),
            driver_version: driver_version.to_string(),
            descriptors: cache.descriptors_sorted(),
        }
    }

    pub fn keys(&self) -> Vec<PsoKey> {
        self.descriptors.iter().map(|d| d.key()).collect()
    }

    /// Serialise to bytes, ready to write to disk.
    pub fn serialise(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&MANIFEST_VERSION.to_le_bytes());
        write_str(&mut out, &self.engine_version);
        write_str(&mut out, &self.driver_version);
        out.extend_from_slice(&(self.descriptors.len() as u32).to_le_bytes());
        for desc in &self.descriptors {
            let bytes = desc.canonical_bytes();
            out.extend_from_slice(&desc.key().0.to_le_bytes());
            out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            out.extend_from_slice(&bytes);
        }
        let crc = crc32(&out);
        out.extend_from_slice(&crc.to_le_bytes());
        out
    }

    /// Parse and fully validate manifest bytes: magic, format version,
    /// CRC-32 checksum, every length field, every descriptor, and that
    /// each stored key matches its descriptor's recomputed key.
    /// Any corruption is an error, never a partial import.
    pub fn deserialise(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < 4 + 4 + 4 {
            return Err(PsoError::Truncated);
        }
        if &bytes[0..4] != MAGIC {
            return Err(PsoError::BadMagic);
        }
        let (payload, crc_bytes) = bytes.split_at(bytes.len() - 4);
        let stored_crc = u32::from_le_bytes(crc_bytes.try_into().unwrap());
        let actual_crc = crc32(payload);
        if stored_crc != actual_crc {
            return Err(PsoError::ChecksumMismatch {
                expected: stored_crc,
                actual: actual_crc,
            });
        }
        let mut r = Reader { bytes: payload, pos: 4 };
        let version = r.u32()?;
        if version != MANIFEST_VERSION {
            return Err(PsoError::UnsupportedManifestVersion(version));
        }
        let engine_version = r.string()?;
        let driver_version = r.string()?;
        let count = r.u32()?;
        if count > MAX_ENTRIES {
            return Err(PsoError::CorruptDescriptor(format!("entry count {count}")));
        }
        let mut descriptors = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let stored_key = r.u64()?;
            let len = r.u32()?;
            if len > MAX_DESCRIPTOR {
                return Err(PsoError::CorruptDescriptor(format!("descriptor length {len}")));
            }
            let desc_bytes = r.take(len as usize)?;
            let desc = PsoDescriptor::from_canonical_bytes(desc_bytes)?;
            if desc.key().0 != stored_key {
                return Err(PsoError::CorruptDescriptor(
                    "stored key does not match descriptor".into(),
                ));
            }
            descriptors.push(desc);
        }
        if r.pos != payload.len() {
            return Err(PsoError::CorruptDescriptor("trailing bytes in manifest".into()));
        }
        Ok(Self { engine_version, driver_version, descriptors })
    }

    /// Check this manifest against the running engine/driver versions.
    /// A mismatch means the disk cache it describes is stale and must be
    /// discarded (and the manifest rewritten after the next warm-up).
    pub fn validate_for(&self, engine_version: &str, driver_version: &str) -> Result<()> {
        if self.engine_version != engine_version {
            return Err(PsoError::VersionInvalidated {
                field: "engine version",
                manifest: self.engine_version.clone(),
                current: engine_version.to_string(),
            });
        }
        if self.driver_version != driver_version {
            return Err(PsoError::VersionInvalidated {
                field: "driver version",
                manifest: self.driver_version.clone(),
                current: driver_version.to_string(),
            });
        }
        Ok(())
    }

    /// Validate versions, then seed `cache` with every descriptor
    /// (marked manifest-seeded, not yet materialised). Returns how many
    /// entries were seeded. On version mismatch nothing is seeded.
    pub fn seed_cache(
        &self,
        cache: &mut PsoCache,
        engine_version: &str,
        driver_version: &str,
    ) -> Result<usize> {
        self.validate_for(engine_version, driver_version)?;
        let mut seeded = 0;
        for desc in &self.descriptors {
            let before = cache.len();
            cache.insert_seeded(desc.clone())?;
            if cache.len() > before {
                seeded += 1;
            }
        }
        Ok(seeded)
    }
}

fn write_str(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as u32).to_le_bytes());
    out.extend_from_slice(s.as_bytes());
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}
impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8]> {
        let end = self.pos.checked_add(n).ok_or(PsoError::Truncated)?;
        let slice = self.bytes.get(self.pos..end).ok_or(PsoError::Truncated)?;
        self.pos = end;
        Ok(slice)
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn string(&mut self) -> Result<String> {
        let len = self.u32()?;
        if len > MAX_STRING {
            return Err(PsoError::CorruptDescriptor(format!("string length {len}")));
        }
        let bytes = self.take(len as usize)?;
        String::from_utf8(bytes.to_vec())
            .map_err(|_| PsoError::CorruptDescriptor("invalid utf8 in manifest".into()))
    }
}
