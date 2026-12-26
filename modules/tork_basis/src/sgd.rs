//! BasisLZ supercompression global data (SGD).
//!
//! ETC1S/BasisLZ keeps its endpoint and selector codebooks, Huffman
//! tables and one image descriptor per stored image in a single
//! global block every level depends on. This module parses and
//! validates that block's *structure*; decoding the codebooks is the
//! native transcoder's job (queued FFI, see README) — nothing here
//! pretends to decode ETC1S data.
//!
//! Layout: `endpointCount u16`, `selectorCount u16`, then four `u32`
//! byte lengths (endpoints, selectors, tables, extended), then
//! `imageDescs` (20 bytes each), then the four data blobs in order.

use crate::error::{put_u32, u16le, u32le, BasisError, Result};

pub const SGD_HEADER_BYTES: usize = 20;
pub const IMAGE_DESC_BYTES: usize = 20;

/// Per-image slice locations inside its mip level's stored bytes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ImageDesc {
    pub image_flags: u32,
    pub rgb_slice_byte_offset: u32,
    pub rgb_slice_byte_length: u32,
    pub alpha_slice_byte_offset: u32,
    pub alpha_slice_byte_length: u32,
}

impl ImageDesc {
    pub fn has_alpha_slice(&self) -> bool {
        self.alpha_slice_byte_length > 0
    }
}

/// Parsed BasisLZ global data. The codebook/table blobs are kept as
/// opaque bytes: structurally validated, never decoded here.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Sgd {
    pub endpoint_count: u16,
    pub selector_count: u16,
    pub image_descs: Vec<ImageDesc>,
    pub endpoints: Vec<u8>,
    pub selectors: Vec<u8>,
    pub tables: Vec<u8>,
    pub extended: Vec<u8>,
}

impl Sgd {
    /// Images a header implies: levels x layers x faces (each >= 1).
    pub fn expected_image_count(levels: u32, layers: u32, faces: u32) -> usize {
        levels.max(1) as usize * layers.max(1) as usize * faces.max(1) as usize
    }

    /// Parse an SGD section, checking it holds exactly
    /// `expected_images` descriptors and that the four blob lengths
    /// account for every remaining byte.
    pub fn parse(section: &[u8], expected_images: usize) -> Result<Sgd> {
        let bad = |m: &'static str| Err(BasisError::InvalidSgd(m));
        if section.len() < SGD_HEADER_BYTES {
            return Err(BasisError::Truncated {
                what: "BasisLZ global data",
                needed: SGD_HEADER_BYTES,
                have: section.len(),
            });
        }
        let endpoint_count = u16le(section, 0);
        let selector_count = u16le(section, 2);
        let endpoints_len = u32le(section, 4) as usize;
        let selectors_len = u32le(section, 8) as usize;
        let tables_len = u32le(section, 12) as usize;
        let extended_len = u32le(section, 16) as usize;
        if endpoint_count == 0 || selector_count == 0 {
            return bad("endpoint/selector counts must be > 0");
        }
        let descs_end = SGD_HEADER_BYTES
            .checked_add(expected_images * IMAGE_DESC_BYTES)
            .ok_or(BasisError::InvalidSgd("image descriptor count overflows"))?;
        let total = descs_end
            .checked_add(endpoints_len + selectors_len + tables_len + extended_len)
            .ok_or(BasisError::InvalidSgd("blob lengths overflow"))?;
        if total != section.len() {
            return bad("SGD lengths do not add up to sgdByteLength");
        }
        let mut image_descs = Vec::with_capacity(expected_images);
        for i in 0..expected_images {
            let at = SGD_HEADER_BYTES + i * IMAGE_DESC_BYTES;
            image_descs.push(ImageDesc {
                image_flags: u32le(section, at),
                rgb_slice_byte_offset: u32le(section, at + 4),
                rgb_slice_byte_length: u32le(section, at + 8),
                alpha_slice_byte_offset: u32le(section, at + 12),
                alpha_slice_byte_length: u32le(section, at + 16),
            });
        }
        let mut at = descs_end;
        let mut take = |n: usize| {
            let v = section[at..at + n].to_vec();
            at += n;
            v
        };
        Ok(Sgd {
            endpoint_count,
            selector_count,
            image_descs,
            endpoints: take(endpoints_len),
            selectors: take(selectors_len),
            tables: take(tables_len),
            extended: take(extended_len),
        })
    }

    /// Check every image slice fits inside a stored level. Slice
    /// offsets are relative to their own level's data; `level_lengths`
    /// are the stored byte lengths, largest level first. Descriptors
    /// are grouped by level in that same order, `per_level` images
    /// (layers x faces) per level.
    pub fn validate_slices(&self, level_lengths: &[u64], per_level: usize) -> Result<()> {
        if per_level == 0 || self.image_descs.len() != level_lengths.len() * per_level {
            return Err(BasisError::InvalidSgd(
                "image descriptor count does not match levels x layers x faces",
            ));
        }
        for (i, d) in self.image_descs.iter().enumerate() {
            let level_len = level_lengths[i / per_level];
            let fits = |off: u32, len: u32| off as u64 + len as u64 <= level_len;
            if d.rgb_slice_byte_length == 0 || !fits(d.rgb_slice_byte_offset, d.rgb_slice_byte_length)
            {
                return Err(BasisError::InvalidSgd("RGB slice overruns its mip level"));
            }
            if d.has_alpha_slice()
                && !fits(d.alpha_slice_byte_offset, d.alpha_slice_byte_length)
            {
                return Err(BasisError::InvalidSgd("alpha slice overruns its mip level"));
            }
        }
        Ok(())
    }

    /// Serialise back to an SGD section (inverse of [`Sgd::parse`]).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&self.endpoint_count.to_le_bytes());
        out.extend_from_slice(&self.selector_count.to_le_bytes());
        for blob in [&self.endpoints, &self.selectors, &self.tables, &self.extended] {
            put_u32(&mut out, blob.len() as u32);
        }
        for d in &self.image_descs {
            for v in [
                d.image_flags,
                d.rgb_slice_byte_offset,
                d.rgb_slice_byte_length,
                d.alpha_slice_byte_offset,
                d.alpha_slice_byte_length,
            ] {
                put_u32(&mut out, v);
            }
        }
        for blob in [&self.endpoints, &self.selectors, &self.tables, &self.extended] {
            out.extend_from_slice(blob);
        }
        out
    }
}
