//! Khronos Data Format Descriptor (DFD), basic block.
//!
//! KTX2 carries a DFD so a loader knows exactly how texels are stored
//! even when `vkFormat` is `VK_FORMAT_UNDEFINED` — which is precisely
//! the Basis Universal case: ETC1S is `colorModel` 163
//! (`KHR_DF_MODEL_ETC1S`) and UASTC is 166 (`KHR_DF_MODEL_UASTC`).
//! Layout: `dfdTotalSize u32`, then descriptor blocks; the first must
//! be the Khronos basic block (vendorId 0, descriptorType 0).

use crate::error::{put_u32, u16le, u32le, BasisError, Result};

pub const MODEL_RGBSDA: u8 = 1;
pub const MODEL_BC7: u8 = 134;
pub const MODEL_ETC2: u8 = 161;
pub const MODEL_ASTC: u8 = 162;
/// Basis Universal ETC1S (always BasisLZ-supercompressed in KTX2).
pub const MODEL_ETC1S: u8 = 163;
/// Basis Universal UASTC (raw, or Zstd/zlib-supercompressed).
pub const MODEL_UASTC: u8 = 166;

pub const PRIMARIES_BT709: u8 = 1;
pub const TRANSFER_LINEAR: u8 = 1;
pub const TRANSFER_SRGB: u8 = 2;
/// `flags` bit 0: alpha is premultiplied when set.
pub const FLAG_ALPHA_PREMULTIPLIED: u8 = 0x01;

/// One DFD sample (channel) description, 16 bytes on disk.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DfdSample {
    pub bit_offset: u16,
    /// Stored as bitLength-1 on disk; kept decoded here.
    pub bit_length: u8,
    /// Low nibble is the channel id; high nibble holds qualifiers.
    pub channel_type: u8,
    pub sample_position: [u8; 4],
    pub sample_lower: u32,
    pub sample_upper: u32,
}

impl DfdSample {
    pub fn channel_id(&self) -> u8 {
        self.channel_type & 0x0F
    }
}

/// The parsed basic descriptor block. Extra vendor blocks after it
/// (legal in the DFD spec, unused by KTX2 writers we target) are
/// preserved opaquely in `trailing_blocks` so a parse/write roundtrip
/// does not silently drop them.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Dfd {
    pub version_number: u16,
    pub color_model: u8,
    pub color_primaries: u8,
    pub transfer_function: u8,
    pub flags: u8,
    /// Texel block dimensions minus 1, per axis (x, y, z, w).
    pub texel_block_dimensions: [u8; 4],
    /// Bytes per texel block in each of up to 8 planes.
    pub bytes_plane: [u8; 8],
    pub samples: Vec<DfdSample>,
    pub trailing_blocks: Vec<u8>,
}

impl Dfd {
    pub fn is_etc1s(&self) -> bool {
        self.color_model == MODEL_ETC1S
    }
    pub fn is_uastc(&self) -> bool {
        self.color_model == MODEL_UASTC
    }
    pub fn is_basis(&self) -> bool {
        self.is_etc1s() || self.is_uastc()
    }
    pub fn is_srgb(&self) -> bool {
        self.transfer_function == TRANSFER_SRGB
    }
    pub fn alpha_premultiplied(&self) -> bool {
        self.flags & FLAG_ALPHA_PREMULTIPLIED != 0
    }
    /// Texel block footprint in texels (decoded from the -1 storage).
    pub fn block_extent(&self) -> (u32, u32, u32) {
        (
            self.texel_block_dimensions[0] as u32 + 1,
            self.texel_block_dimensions[1] as u32 + 1,
            self.texel_block_dimensions[2] as u32 + 1,
        )
    }
    /// Total bytes of one texel block across all planes.
    pub fn block_bytes(&self) -> u32 {
        self.bytes_plane.iter().map(|&b| b as u32).sum()
    }
    /// ETC1S carries alpha in a second slice/plane; UASTC and plain
    /// formats declare it through an alpha sample (channel id 15).
    pub fn has_alpha(&self) -> bool {
        if self.is_etc1s() {
            return self.bytes_plane[1] > 0;
        }
        self.samples.iter().any(|s| s.channel_id() == 15)
    }

    /// Parse a DFD section (exactly `dfdByteLength` bytes).
    pub fn parse(section: &[u8]) -> Result<Dfd> {
        let bad = |m: &'static str| Err(BasisError::InvalidDfd(m));
        if section.len() < 4 {
            return Err(BasisError::Truncated {
                what: "DFD",
                needed: 4,
                have: section.len(),
            });
        }
        let total = u32le(section, 0) as usize;
        if total != section.len() {
            return bad("dfdTotalSize must equal dfdByteLength");
        }
        // Basic block: 8 bytes of ids/sizes + 16 fixed bytes, then
        // 16 bytes per sample; descriptorBlockSize counts from the
        // vendorId field, i.e. excludes dfdTotalSize.
        if section.len() < 4 + 24 {
            return bad("DFD too small for a basic descriptor block");
        }
        let vendor_id = u16le(section, 4);
        let descriptor_type = u16le(section, 6);
        let version_number = u16le(section, 8);
        let block_size = u16le(section, 10) as usize;
        if vendor_id != 0 || descriptor_type != 0 {
            return bad("first DFD block must be the Khronos basic block");
        }
        if block_size < 24 || (block_size - 24) % 16 != 0 {
            return bad("descriptorBlockSize is not 24 + 16*samples");
        }
        if 4 + block_size > section.len() {
            return bad("descriptor block overruns dfdTotalSize");
        }
        let sample_count = (block_size - 24) / 16;
        if sample_count == 0 {
            return bad("basic DFD block must declare at least one sample");
        }
        let mut samples = Vec::with_capacity(sample_count);
        for i in 0..sample_count {
            let at = 4 + 24 + i * 16;
            samples.push(DfdSample {
                bit_offset: u16le(section, at),
                bit_length: section[at + 2].wrapping_add(1),
                channel_type: section[at + 3],
                sample_position: [
                    section[at + 4],
                    section[at + 5],
                    section[at + 6],
                    section[at + 7],
                ],
                sample_lower: u32le(section, at + 8),
                sample_upper: u32le(section, at + 12),
            });
        }
        let mut texel_block_dimensions = [0u8; 4];
        texel_block_dimensions.copy_from_slice(&section[16..20]);
        let mut bytes_plane = [0u8; 8];
        bytes_plane.copy_from_slice(&section[20..28]);
        let dfd = Dfd {
            version_number,
            color_model: section[12],
            color_primaries: section[13],
            transfer_function: section[14],
            flags: section[15],
            texel_block_dimensions,
            bytes_plane,
            samples,
            trailing_blocks: section[4 + block_size..].to_vec(),
        };
        dfd.validate()?;
        Ok(dfd)
    }

    fn validate(&self) -> Result<()> {
        let bad = |m: &'static str| Err(BasisError::InvalidDfd(m));
        if self.bytes_plane[0] == 0 {
            return bad("bytesPlane0 must be > 0");
        }
        // Planes are filled front-to-back; a gap means corruption.
        let mut seen_zero = false;
        for &b in &self.bytes_plane {
            if b == 0 {
                seen_zero = true;
            } else if seen_zero {
                return bad("bytesPlane entries must not have gaps");
            }
        }
        if self.is_basis() {
            // Both Basis payloads are 4x4-block formats.
            if self.texel_block_dimensions[0] != 3 || self.texel_block_dimensions[1] != 3 {
                return bad("Basis ETC1S/UASTC texel block must be 4x4");
            }
        }
        if self.is_etc1s() && self.bytes_plane[0] != 8 {
            return bad("ETC1S bytesPlane0 must be 8 (one ETC1 block)");
        }
        if self.is_uastc() && self.bytes_plane[0] != 16 {
            return bad("UASTC bytesPlane0 must be 16 (one 128-bit block)");
        }
        Ok(())
    }

    /// Serialise back to a DFD section (inverse of [`Dfd::parse`]).
    pub fn to_bytes(&self) -> Vec<u8> {
        let block_size = 24 + 16 * self.samples.len();
        let total = 4 + block_size + self.trailing_blocks.len();
        let mut out = Vec::with_capacity(total);
        put_u32(&mut out, total as u32);
        out.extend_from_slice(&0u16.to_le_bytes()); // vendorId: Khronos
        out.extend_from_slice(&0u16.to_le_bytes()); // descriptorType: basic
        out.extend_from_slice(&self.version_number.to_le_bytes());
        out.extend_from_slice(&(block_size as u16).to_le_bytes());
        out.push(self.color_model);
        out.push(self.color_primaries);
        out.push(self.transfer_function);
        out.push(self.flags);
        out.extend_from_slice(&self.texel_block_dimensions);
        out.extend_from_slice(&self.bytes_plane);
        for s in &self.samples {
            out.extend_from_slice(&s.bit_offset.to_le_bytes());
            out.push(s.bit_length.wrapping_sub(1));
            out.push(s.channel_type);
            out.extend_from_slice(&s.sample_position);
            put_u32(&mut out, s.sample_lower);
            put_u32(&mut out, s.sample_upper);
        }
        out.extend_from_slice(&self.trailing_blocks);
        debug_assert_eq!(out.len(), total);
        out
    }

    fn basis(color_model: u8, srgb: bool, alpha: bool, plane0: u8) -> Dfd {
        // Channel ids: ETC1S_RGB / UASTC color = 0, alpha = 15.
        let mut samples = vec![DfdSample {
            bit_offset: 0,
            bit_length: plane0 * 8,
            channel_type: 0,
            sample_position: [0; 4],
            sample_lower: 0,
            sample_upper: u32::MAX,
        }];
        let mut bytes_plane = [0u8; 8];
        bytes_plane[0] = plane0;
        if alpha {
            if color_model == MODEL_ETC1S {
                bytes_plane[1] = 8; // separate alpha slice
            }
            samples.push(DfdSample {
                bit_offset: if color_model == MODEL_ETC1S { 64 } else { 0 },
                bit_length: if color_model == MODEL_ETC1S { 64 } else { 128 },
                channel_type: 15,
                sample_position: [0; 4],
                sample_lower: 0,
                sample_upper: u32::MAX,
            });
        }
        Dfd {
            version_number: 2,
            color_model,
            color_primaries: PRIMARIES_BT709,
            transfer_function: if srgb { TRANSFER_SRGB } else { TRANSFER_LINEAR },
            flags: 0,
            texel_block_dimensions: [3, 3, 0, 0],
            bytes_plane,
            samples,
            trailing_blocks: Vec::new(),
        }
    }

    /// DFD for an ETC1S (BasisLZ) payload.
    pub fn etc1s(srgb: bool, alpha: bool) -> Dfd {
        Dfd::basis(MODEL_ETC1S, srgb, alpha, 8)
    }
    /// DFD for a UASTC payload.
    pub fn uastc(srgb: bool, alpha: bool) -> Dfd {
        Dfd::basis(MODEL_UASTC, srgb, alpha, 16)
    }
    /// DFD for uncompressed RGBA8 (the universal fallback target).
    pub fn rgba8(srgb: bool) -> Dfd {
        let samples = (0..4)
            .map(|i| DfdSample {
                bit_offset: i * 8,
                bit_length: 8,
                channel_type: [0, 1, 2, 15][i as usize],
                sample_position: [0; 4],
                sample_lower: 0,
                sample_upper: 255,
            })
            .collect();
        let mut bytes_plane = [0u8; 8];
        bytes_plane[0] = 4;
        Dfd {
            version_number: 2,
            color_model: MODEL_RGBSDA,
            color_primaries: PRIMARIES_BT709,
            transfer_function: if srgb { TRANSFER_SRGB } else { TRANSFER_LINEAR },
            flags: 0,
            texel_block_dimensions: [0, 0, 0, 0],
            bytes_plane,
            samples,
            trailing_blocks: Vec::new(),
        }
    }
}
