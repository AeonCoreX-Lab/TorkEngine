//! GPU texture formats a Basis payload can be transcoded into, and
//! the plain formats this crate sizes directly.
//!
//! `vk_format` values are the Vulkan `VkFormat` enumerants. Only the
//! formats TorkEngine's transcode ladder actually targets are listed;
//! this is deliberately not a full VkFormat table.

/// A concrete GPU-side texture format (transcode target or stored
/// plain format).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GpuFormat {
    /// ASTC 4x4, 16 bytes/block — best quality per byte on mobile.
    Astc4x4,
    /// BC7, 16 bytes/block — desktop high quality.
    Bc7,
    /// BC3 (DXT5), 16 bytes/block — desktop with alpha, older GPUs.
    Bc3,
    /// BC1 (DXT1) RGB, 8 bytes/block — desktop opaque, older GPUs.
    Bc1Rgb,
    /// ETC2 RGBA8, 16 bytes/block — OpenGL ES 3.0 baseline.
    Etc2Rgba,
    /// ETC2 RGB8, 8 bytes/block — opaque ES 3.0 baseline.
    Etc2Rgb,
    /// Uncompressed RGBA8, 4 bytes/texel — universal fallback.
    Rgba32,
}

impl GpuFormat {
    /// Texel block footprint (width, height); 1x1 for uncompressed.
    pub fn block_extent(self) -> (u32, u32) {
        match self {
            GpuFormat::Rgba32 => (1, 1),
            _ => (4, 4),
        }
    }
    /// Bytes per texel block (per texel for `Rgba32`).
    pub fn block_bytes(self) -> u32 {
        match self {
            GpuFormat::Bc1Rgb | GpuFormat::Etc2Rgb => 8,
            GpuFormat::Rgba32 => 4,
            _ => 16,
        }
    }
    pub fn has_alpha(self) -> bool {
        !matches!(self, GpuFormat::Bc1Rgb | GpuFormat::Etc2Rgb)
    }
    pub fn is_block_compressed(self) -> bool {
        !matches!(self, GpuFormat::Rgba32)
    }
    /// Vulkan `VkFormat` value, sRGB or UNORM variant.
    pub fn vk_format(self, srgb: bool) -> u32 {
        // VK_FORMAT_* enumerants (Vulkan core).
        let (unorm, srgb_v) = match self {
            GpuFormat::Rgba32 => (37, 43),    // R8G8B8A8
            GpuFormat::Bc1Rgb => (131, 132),  // BC1_RGB
            GpuFormat::Bc3 => (137, 138),     // BC3
            GpuFormat::Bc7 => (145, 146),     // BC7
            GpuFormat::Etc2Rgb => (147, 148), // ETC2_R8G8B8
            GpuFormat::Etc2Rgba => (151, 152), // ETC2_R8G8B8A8
            GpuFormat::Astc4x4 => (157, 158), // ASTC_4x4
        };
        if srgb { srgb_v } else { unorm }
    }
    /// Reverse lookup for the formats above (either colour space).
    pub fn from_vk_format(vk_format: u32) -> Option<(GpuFormat, bool)> {
        const ALL: [GpuFormat; 7] = [
            GpuFormat::Astc4x4,
            GpuFormat::Bc7,
            GpuFormat::Bc3,
            GpuFormat::Bc1Rgb,
            GpuFormat::Etc2Rgba,
            GpuFormat::Etc2Rgb,
            GpuFormat::Rgba32,
        ];
        for f in ALL {
            if f.vk_format(false) == vk_format {
                return Some((f, false));
            }
            if f.vk_format(true) == vk_format {
                return Some((f, true));
            }
        }
        None
    }
    pub fn name(self) -> &'static str {
        match self {
            GpuFormat::Astc4x4 => "ASTC 4x4",
            GpuFormat::Bc7 => "BC7",
            GpuFormat::Bc3 => "BC3",
            GpuFormat::Bc1Rgb => "BC1 RGB",
            GpuFormat::Etc2Rgba => "ETC2 RGBA",
            GpuFormat::Etc2Rgb => "ETC2 RGB",
            GpuFormat::Rgba32 => "RGBA32",
        }
    }
}

/// What a KTX2 file's payload actually is, detected from the DFD
/// colour model + supercompression scheme (never from the extension).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PayloadKind {
    /// ETC1S blocks, BasisLZ-supercompressed, SGD present.
    Etc1s,
    /// UASTC blocks stored raw (scheme None).
    Uastc,
    /// UASTC blocks under Zstd/zlib supercompression.
    UastcSupercompressed,
    /// A plain GPU format named by `vkFormat` (maybe supercompressed).
    Plain,
}

impl PayloadKind {
    pub fn is_basis(self) -> bool {
        !matches!(self, PayloadKind::Plain)
    }
    pub fn name(self) -> &'static str {
        match self {
            PayloadKind::Etc1s => "ETC1S (BasisLZ)",
            PayloadKind::Uastc => "UASTC",
            PayloadKind::UastcSupercompressed => "UASTC (supercompressed)",
            PayloadKind::Plain => "plain GPU format",
        }
    }
}
