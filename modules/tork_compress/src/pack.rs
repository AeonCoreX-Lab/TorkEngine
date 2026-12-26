//! Save-pack container: many named, individually compressed entries in one
//! file (save slots, asset bundles, replay packs).
//!
//! ```text
//! header:  magic "TORKPACK" (8) | version u16 LE (=1) | entry count u32 LE
//! entry:   name len u16 LE | name (UTF-8, '/'-separated, no "..")
//!          codec tag u8 | level i8
//!          original len u64 LE | stored len u64 LE
//!          CRC-32 of original data u32 LE | payload (stored len bytes)
//! trailer: CRC-32 of every preceding byte, u32 LE
//! ```
//!
//! Two CRC layers on purpose: the trailer catches any tampering or
//! truncation of the container itself, the per-entry CRC catches a payload
//! that decodes to the wrong bytes even if the trailer was recomputed.

use crate::codec::{compress_raw, decompress_raw, Codec, Options};
use crate::crc::crc32;
use crate::error::{CompressError, Result};
use std::collections::HashSet;

pub(crate) const PACK_MAGIC: &[u8; 8] = b"TORKPACK";
pub(crate) const PACK_VERSION: u16 = 1;
const HEADER_LEN: usize = 8 + 2 + 4;
const TRAILER_LEN: usize = 4;

/// Metadata for one pack entry, without decompressing it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryInfo {
    pub name: String,
    pub codec: Codec,
    pub level: i32,
    pub original_len: u64,
    pub stored_len: u64,
    pub crc32: u32,
}

struct StoredEntry {
    info: EntryInfo,
    payload_offset: usize,
}

/// Builds a save-pack in memory.
#[derive(Default)]
pub struct PackBuilder {
    entries: Vec<(String, Options, Vec<u8>)>,
    names: HashSet<String>,
}

impl PackBuilder {
    pub fn new() -> PackBuilder {
        PackBuilder::default()
    }

    /// Add one entry. Names are '/'-separated relative paths such as
    /// `"saves/slot1/state.bin"`; absolute names and `..` are rejected so a
    /// pack can be unpacked to disk safely.
    pub fn add(&mut self, name: &str, data: &[u8], options: Options) -> Result<&mut Self> {
        validate_name(name)?;
        options.codec.validate_level(options.level)?;
        if !self.names.insert(name.to_string()) {
            return Err(CompressError::DuplicateEntry(name.to_string()));
        }
        self.entries
            .push((name.to_string(), options, data.to_vec()));
        Ok(self)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Serialize the pack.
    pub fn build(&self) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        out.extend_from_slice(PACK_MAGIC);
        out.extend_from_slice(&PACK_VERSION.to_le_bytes());
        out.extend_from_slice(&(self.entries.len() as u32).to_le_bytes());
        for (name, options, data) in &self.entries {
            let payload = compress_raw(data, *options)?;
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.push(options.codec.tag());
            out.push(options.level as i8 as u8);
            out.extend_from_slice(&(data.len() as u64).to_le_bytes());
            out.extend_from_slice(&(payload.len() as u64).to_le_bytes());
            out.extend_from_slice(&crc32(data).to_le_bytes());
            out.extend_from_slice(&payload);
        }
        let trailer = crc32(&out);
        out.extend_from_slice(&trailer.to_le_bytes());
        Ok(out)
    }
}

fn validate_name(name: &str) -> Result<()> {
    let bad = name.is_empty()
        || name.len() > u16::MAX as usize
        || name.starts_with('/')
        || name.contains('\\')
        || name.split('/').any(|part| part.is_empty() || part == "." || part == "..");
    if bad {
        return Err(CompressError::InvalidEntryName(name.to_string()));
    }
    Ok(())
}

/// A parsed save-pack. Parsing validates structure and the trailer CRC;
/// entry payloads are decompressed (and CRC-checked) on demand.
pub struct Pack {
    bytes: Vec<u8>,
    entries: Vec<StoredEntry>,
}

impl Pack {
    pub fn parse(bytes: Vec<u8>) -> Result<Pack> {
        if bytes.len() < HEADER_LEN + TRAILER_LEN {
            return Err(CompressError::Truncated);
        }
        if &bytes[0..8] != PACK_MAGIC {
            return Err(CompressError::BadMagic);
        }
        let version = u16::from_le_bytes(bytes[8..10].try_into().unwrap());
        if version != PACK_VERSION {
            return Err(CompressError::UnsupportedVersion(version));
        }
        let body_end = bytes.len() - TRAILER_LEN;
        let expected_trailer =
            u32::from_le_bytes(bytes[body_end..].try_into().unwrap());
        let actual_trailer = crc32(&bytes[..body_end]);
        if actual_trailer != expected_trailer {
            return Err(CompressError::CrcMismatch {
                expected: expected_trailer,
                actual: actual_trailer,
            });
        }
        let count = u32::from_le_bytes(bytes[10..14].try_into().unwrap()) as usize;
        let mut entries = Vec::with_capacity(count);
        let mut seen = HashSet::new();
        let mut pos = HEADER_LEN;
        for _ in 0..count {
            let name_len = read_u16(&bytes, &mut pos, body_end)? as usize;
            let name_bytes = read_slice(&bytes, &mut pos, name_len, body_end)?;
            let name = String::from_utf8(name_bytes.to_vec())
                .map_err(|_| CompressError::InvalidEntryName("<non-utf8>".to_string()))?;
            validate_name(&name)?;
            if !seen.insert(name.clone()) {
                return Err(CompressError::DuplicateEntry(name));
            }
            let codec = Codec::from_tag(read_u8(&bytes, &mut pos, body_end)?)?;
            let level = read_u8(&bytes, &mut pos, body_end)? as i8 as i32;
            codec.validate_level(level)?;
            let original_len = read_u64(&bytes, &mut pos, body_end)?;
            let stored_len = read_u64(&bytes, &mut pos, body_end)?;
            let entry_crc = read_u32(&bytes, &mut pos, body_end)?;
            let payload_offset = pos;
            // Bounds-check the payload without copying it.
            let _ = read_slice(&bytes, &mut pos, stored_len as usize, body_end)?;
            entries.push(StoredEntry {
                info: EntryInfo {
                    name,
                    codec,
                    level,
                    original_len,
                    stored_len,
                    crc32: entry_crc,
                },
                payload_offset,
            });
        }
        if pos != body_end {
            return Err(CompressError::TrailingBytes(body_end - pos));
        }
        Ok(Pack { bytes, entries })
    }

    pub fn entries(&self) -> Vec<&EntryInfo> {
        self.entries.iter().map(|e| &e.info).collect()
    }

    pub fn contains(&self, name: &str) -> bool {
        self.entries.iter().any(|e| e.info.name == name)
    }

    /// Decompress one entry, verifying its length and CRC-32.
    pub fn get(&self, name: &str) -> Result<Vec<u8>> {
        let entry = self
            .entries
            .iter()
            .find(|e| e.info.name == name)
            .ok_or_else(|| CompressError::EntryNotFound(name.to_string()))?;
        let start = entry.payload_offset;
        let end = start + entry.info.stored_len as usize;
        let data = decompress_raw(
            entry.info.codec,
            &self.bytes[start..end],
            entry.info.original_len,
        )?;
        let actual = crc32(&data);
        if actual != entry.info.crc32 {
            return Err(CompressError::CrcMismatch {
                expected: entry.info.crc32,
                actual,
            });
        }
        Ok(data)
    }

    /// Decompress and CRC-check every entry (full integrity check).
    pub fn verify(&self) -> Result<()> {
        for entry in &self.entries {
            self.get(&entry.info.name)?;
        }
        Ok(())
    }
}

fn read_slice<'a>(bytes: &'a [u8], pos: &mut usize, len: usize, limit: usize) -> Result<&'a [u8]> {
    if *pos > limit || len > limit - *pos {
        return Err(CompressError::Truncated);
    }
    let slice = &bytes[*pos..*pos + len];
    *pos += len;
    Ok(slice)
}

fn read_u8(bytes: &[u8], pos: &mut usize, limit: usize) -> Result<u8> {
    Ok(read_slice(bytes, pos, 1, limit)?[0])
}

fn read_u16(bytes: &[u8], pos: &mut usize, limit: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(
        read_slice(bytes, pos, 2, limit)?.try_into().unwrap(),
    ))
}

fn read_u32(bytes: &[u8], pos: &mut usize, limit: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(
        read_slice(bytes, pos, 4, limit)?.try_into().unwrap(),
    ))
}

fn read_u64(bytes: &[u8], pos: &mut usize, limit: usize) -> Result<u64> {
    Ok(u64::from_le_bytes(
        read_slice(bytes, pos, 8, limit)?.try_into().unwrap(),
    ))
}
