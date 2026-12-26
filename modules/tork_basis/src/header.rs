//! KTX2 header + section index (the fixed 80-byte prefix).
//!
//! Layout per the Khronos KTX 2.0 specification
//! (https://registry.khronos.org/KTX/specs/2.0/ktxspec.v2.html):
//! 12-byte identifier, nine `u32` header fields, then the index
//! (`dfd`/`kvd` as `u32` offset+length, `sgd` as `u64` offset+length).
//! All integers are little-endian.

use crate::error::{u32le, u64le, BasisError, Result};

/// «KTX 20» CR LF Ctrl-Z LF.
pub const IDENTIFIER: [u8; 12] = [
    0xAB, 0x4B, 0x54, 0x58, 0x20, 0x32, 0x30, 0xBB, 0x0D, 0x0A, 0x1A, 0x0A,
];

/// Size of identifier + header + index, before the level index.
pub const HEADER_BYTES: usize = 80;
/// Size of one level-index entry (three `u64`s).
pub const LEVEL_INDEX_BYTES: usize = 24;

/// `supercompressionScheme` values from the KTX2 specification.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Supercompression {
    /// 0 — level data is stored as-is.
    None,
    /// 1 — BasisLZ: ETC1S payload plus global codebook data (SGD).
    BasisLz,
    /// 2 — Zstandard over the (usually UASTC or plain) level data.
    Zstandard,
    /// 3 — zlib/DEFLATE over the level data.
    Zlib,
}

impl Supercompression {
    pub fn from_u32(v: u32) -> Result<Self> {
        Ok(match v {
            0 => Supercompression::None,
            1 => Supercompression::BasisLz,
            2 => Supercompression::Zstandard,
            3 => Supercompression::Zlib,
            other => return Err(BasisError::UnknownSupercompression(other)),
        })
    }
    pub fn as_u32(self) -> u32 {
        match self {
            Supercompression::None => 0,
            Supercompression::BasisLz => 1,
            Supercompression::Zstandard => 2,
            Supercompression::Zlib => 3,
        }
    }
    /// Only BasisLZ carries supercompression global data in KTX2 as
    /// ratified; the other schemes must have `sgdByteLength == 0`.
    pub fn has_global_data(self) -> bool {
        matches!(self, Supercompression::BasisLz)
    }
}

/// The parsed 80-byte prefix. Section offsets are kept raw here;
/// [`crate::ktx2::Ktx2File::parse`] validates them against the file.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Header {
    /// Vulkan `VkFormat`; 0 (`VK_FORMAT_UNDEFINED`) for Basis payloads.
    pub vk_format: u32,
    /// Byte size of the texel data type; 1 for block-compressed/Basis.
    pub type_size: u32,
    pub pixel_width: u32,
    /// 0 for 1D textures.
    pub pixel_height: u32,
    /// 0 for 1D/2D/cubemap textures.
    pub pixel_depth: u32,
    /// Array layers; 0 when not an array texture.
    pub layer_count: u32,
    /// 1, or 6 for cubemaps.
    pub face_count: u32,
    /// Stored mip levels; 0 = base level only, loader may generate.
    pub level_count: u32,
    pub supercompression: Supercompression,
    pub dfd_byte_offset: u32,
    pub dfd_byte_length: u32,
    pub kvd_byte_offset: u32,
    pub kvd_byte_length: u32,
    pub sgd_byte_offset: u64,
    pub sgd_byte_length: u64,
}

impl Header {
    /// Number of level-index entries physically present.
    pub fn stored_levels(&self) -> u32 {
        self.level_count.max(1)
    }
    /// Array layers physically present (0 means a single image).
    pub fn stored_layers(&self) -> u32 {
        self.layer_count.max(1)
    }
    pub fn is_cubemap(&self) -> bool {
        self.face_count == 6
    }
    /// Byte offset where the level index ends and sections may begin.
    pub fn level_index_end(&self) -> u64 {
        HEADER_BYTES as u64 + LEVEL_INDEX_BYTES as u64 * self.stored_levels() as u64
    }

    /// Parse and field-validate the prefix. `bytes` is the whole file.
    pub fn parse(bytes: &[u8]) -> Result<Header> {
        if bytes.len() < HEADER_BYTES {
            return Err(BasisError::Truncated {
                what: "KTX2 header",
                needed: HEADER_BYTES,
                have: bytes.len(),
            });
        }
        if bytes[..12] != IDENTIFIER {
            return Err(BasisError::BadIdentifier);
        }
        let h = Header {
            vk_format: u32le(bytes, 12),
            type_size: u32le(bytes, 16),
            pixel_width: u32le(bytes, 20),
            pixel_height: u32le(bytes, 24),
            pixel_depth: u32le(bytes, 28),
            layer_count: u32le(bytes, 32),
            face_count: u32le(bytes, 36),
            level_count: u32le(bytes, 40),
            supercompression: Supercompression::from_u32(u32le(bytes, 44))?,
            dfd_byte_offset: u32le(bytes, 48),
            dfd_byte_length: u32le(bytes, 52),
            kvd_byte_offset: u32le(bytes, 56),
            kvd_byte_length: u32le(bytes, 60),
            sgd_byte_offset: u64le(bytes, 64),
            sgd_byte_length: u64le(bytes, 72),
        };
        h.validate_fields()?;
        Ok(h)
    }

    /// Specification rules that do not need the rest of the file.
    pub fn validate_fields(&self) -> Result<()> {
        let bad = |m: &'static str| Err(BasisError::InvalidHeader(m));
        if self.pixel_width == 0 {
            return bad("pixelWidth must be > 0");
        }
        if self.type_size == 0 {
            return bad("typeSize must be > 0");
        }
        if self.face_count != 1 && self.face_count != 6 {
            return bad("faceCount must be 1 or 6");
        }
        if self.is_cubemap() {
            if self.pixel_width != self.pixel_height {
                return bad("cubemap faces must be square");
            }
            if self.pixel_depth != 0 {
                return bad("cubemap pixelDepth must be 0");
            }
        }
        if self.pixel_height == 0 && self.pixel_depth != 0 {
            return bad("1D texture (pixelHeight 0) must have pixelDepth 0");
        }
        // levelCount may not exceed the full mip chain of the largest
        // dimension; 0 and 1 both mean a single stored level.
        let max_dim = self
            .pixel_width
            .max(self.pixel_height)
            .max(self.pixel_depth);
        let full_chain = 32 - max_dim.leading_zeros(); // floor(log2)+1
        if self.level_count > full_chain {
            return bad("levelCount exceeds the full mip chain");
        }
        if self.dfd_byte_length == 0 {
            return bad("DFD is mandatory (dfdByteLength 0)");
        }
        if (self.kvd_byte_length == 0) != (self.kvd_byte_offset == 0) {
            return bad("kvdByteOffset must be 0 exactly when kvdByteLength is 0");
        }
        if (self.sgd_byte_length == 0) != (self.sgd_byte_offset == 0) {
            return bad("sgdByteOffset must be 0 exactly when sgdByteLength is 0");
        }
        if self.supercompression.has_global_data() && self.sgd_byte_length == 0 {
            return bad("BasisLZ requires supercompression global data");
        }
        if !self.supercompression.has_global_data() && self.sgd_byte_length != 0 {
            return bad("only BasisLZ may carry supercompression global data");
        }
        if self.sgd_byte_length > 0 && self.sgd_byte_offset % 8 != 0 {
            return bad("SGD must start on an 8-byte boundary");
        }
        Ok(())
    }

    /// Serialise the 80-byte prefix.
    pub fn write_to(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&IDENTIFIER);
        for v in [
            self.vk_format,
            self.type_size,
            self.pixel_width,
            self.pixel_height,
            self.pixel_depth,
            self.layer_count,
            self.face_count,
            self.level_count,
            self.supercompression.as_u32(),
            self.dfd_byte_offset,
            self.dfd_byte_length,
            self.kvd_byte_offset,
            self.kvd_byte_length,
        ] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&self.sgd_byte_offset.to_le_bytes());
        out.extend_from_slice(&self.sgd_byte_length.to_le_bytes());
        debug_assert_eq!(out.len() % HEADER_BYTES, 0);
    }
}
