//! Unified one-shot compression over zstd and LZ4.
//!
//! `compress` produces a self-describing blob so `decompress` needs no
//! out-of-band parameters:
//!
//! ```text
//! offset  size  field
//! 0       4     magic "TKC1"
//! 4       1     codec tag (1 = zstd, 2 = lz4)
//! 5       1     level (i8, as requested)
//! 6       8     original length (u64 LE)
//! 14      4     CRC-32 of the original data (u32 LE)
//! 18      ..    codec payload
//! ```
//!
//! `compress_raw` / `decompress_raw` skip the header for callers that
//! already store codec/length themselves (the save-pack does).

use crate::crc::crc32;
use crate::error::{CompressError, Result};

pub(crate) const BLOB_MAGIC: &[u8; 4] = b"TKC1";
pub(crate) const BLOB_HEADER_LEN: usize = 18;

/// Which codec to use. zstd favours ratio; LZ4 favours speed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    Zstd,
    Lz4,
}

impl Codec {
    pub fn tag(self) -> u8 {
        match self {
            Codec::Zstd => 1,
            Codec::Lz4 => 2,
        }
    }

    pub fn from_tag(tag: u8) -> Result<Codec> {
        match tag {
            1 => Ok(Codec::Zstd),
            2 => Ok(Codec::Lz4),
            other => Err(CompressError::UnknownCodec(other)),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Codec::Zstd => "zstd",
            Codec::Lz4 => "lz4",
        }
    }

    /// Accepted level range. zstd really uses 1..=22 (negative levels are
    /// accepted by the library but this API keeps the documented positive
    /// range). `lz4_flex` block compression has a single mode, so the
    /// level is validated against the conventional LZ4 range 0..=12 and
    /// otherwise ignored — see README.
    pub fn level_range(self) -> (i32, i32) {
        match self {
            Codec::Zstd => (1, 22),
            Codec::Lz4 => (0, 12),
        }
    }

    pub fn validate_level(self, level: i32) -> Result<()> {
        let (min, max) = self.level_range();
        if level < min || level > max {
            return Err(CompressError::InvalidLevel {
                codec: self.name(),
                level,
            });
        }
        Ok(())
    }
}

/// Compression settings: codec + level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    pub codec: Codec,
    pub level: i32,
}

impl Options {
    pub fn new(codec: Codec, level: i32) -> Options {
        Options { codec, level }
    }

    /// Fastest reasonable setting (zstd 1 / LZ4 default).
    pub fn fast(codec: Codec) -> Options {
        Options {
            codec,
            level: match codec {
                Codec::Zstd => 1,
                Codec::Lz4 => 0,
            },
        }
    }

    /// Balanced default for save data and asset packs.
    pub fn balanced(codec: Codec) -> Options {
        Options {
            codec,
            level: match codec {
                Codec::Zstd => 3,
                Codec::Lz4 => 0,
            },
        }
    }

    /// Best ratio; zstd 19 is slow and meant for offline packing.
    pub fn max(codec: Codec) -> Options {
        Options {
            codec,
            level: match codec {
                Codec::Zstd => 19,
                Codec::Lz4 => 12,
            },
        }
    }
}

impl Default for Options {
    fn default() -> Self {
        Options::balanced(Codec::Zstd)
    }
}

/// Compress `data` into a self-describing blob (header + payload).
pub fn compress(data: &[u8], options: Options) -> Result<Vec<u8>> {
    let payload = compress_raw(data, options)?;
    let mut out = Vec::with_capacity(BLOB_HEADER_LEN + payload.len());
    out.extend_from_slice(BLOB_MAGIC);
    out.push(options.codec.tag());
    out.push(options.level as i8 as u8);
    out.extend_from_slice(&(data.len() as u64).to_le_bytes());
    out.extend_from_slice(&crc32(data).to_le_bytes());
    out.extend_from_slice(&payload);
    Ok(out)
}

/// Decompress a blob produced by [`compress`], verifying length and CRC-32.
pub fn decompress(blob: &[u8]) -> Result<Vec<u8>> {
    if blob.len() < BLOB_HEADER_LEN {
        return Err(CompressError::Truncated);
    }
    if &blob[0..4] != BLOB_MAGIC {
        return Err(CompressError::BadMagic);
    }
    let codec = Codec::from_tag(blob[4])?;
    let original_len = u64::from_le_bytes(blob[6..14].try_into().unwrap());
    let expected_crc = u32::from_le_bytes(blob[14..18].try_into().unwrap());
    let data = decompress_raw(codec, &blob[BLOB_HEADER_LEN..], original_len)?;
    let actual_crc = crc32(&data);
    if actual_crc != expected_crc {
        return Err(CompressError::CrcMismatch {
            expected: expected_crc,
            actual: actual_crc,
        });
    }
    Ok(data)
}

/// Compress without the self-describing header.
pub fn compress_raw(data: &[u8], options: Options) -> Result<Vec<u8>> {
    options.codec.validate_level(options.level)?;
    match options.codec {
        Codec::Zstd => zstd::bulk::compress(data, options.level)
            .map_err(|e| CompressError::Codec(e.to_string())),
        // Block format; the caller records the original length.
        Codec::Lz4 => Ok(lz4_flex::block::compress(data)),
    }
}

/// Decompress a raw payload whose original length is known.
pub fn decompress_raw(codec: Codec, payload: &[u8], original_len: u64) -> Result<Vec<u8>> {
    let data = match codec {
        Codec::Zstd => zstd::bulk::decompress(payload, original_len as usize)
            .map_err(|e| CompressError::Codec(e.to_string()))?,
        Codec::Lz4 => lz4_flex::block::decompress(payload, original_len as usize)
            .map_err(|e| CompressError::Codec(e.to_string()))?,
    };
    if data.len() as u64 != original_len {
        return Err(CompressError::LengthMismatch {
            expected: original_len,
            actual: data.len() as u64,
        });
    }
    Ok(data)
}
