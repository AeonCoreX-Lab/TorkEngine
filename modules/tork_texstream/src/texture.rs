//! Texture descriptors and mip-chain sizing.
//!
//! Sizes are computed, never stored per level by the caller, so the
//! registry, the budget accounting and the request queue can never
//! disagree about how big a mip is. Block-compressed formats round each
//! level's dimensions up to whole 4x4 blocks, as GPUs require.

use crate::error::{Result, TexStreamError};

/// Pixel formats the streamer can size. `bits_per_texel` is the
/// *effective* rate for block formats (BC1: 4, BC7/ASTC 4x4: 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextureFormat {
    R8,
    Rg8,
    Rgba8,
    Rgba16Float,
    Rgba32Float,
    Bc1,
    Bc3,
    Bc7,
    Astc4x4,
    Etc2Rgb,
}

impl TextureFormat {
    pub fn bits_per_texel(self) -> u64 {
        match self {
            TextureFormat::R8 => 8,
            TextureFormat::Rg8 => 16,
            TextureFormat::Rgba8 => 32,
            TextureFormat::Rgba16Float => 64,
            TextureFormat::Rgba32Float => 128,
            TextureFormat::Bc1 | TextureFormat::Etc2Rgb => 4,
            TextureFormat::Bc3 | TextureFormat::Bc7 | TextureFormat::Astc4x4 => 8,
        }
    }
    pub fn is_block_compressed(self) -> bool {
        matches!(
            self,
            TextureFormat::Bc1
                | TextureFormat::Bc3
                | TextureFormat::Bc7
                | TextureFormat::Astc4x4
                | TextureFormat::Etc2Rgb
        )
    }
}

/// Static description of a streamable texture.
#[derive(Debug, Clone, PartialEq)]
pub struct TextureDesc {
    pub id: u64,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub format: TextureFormat,
    /// Number of mip levels; `None` means the full chain down to 1x1.
    pub mip_levels: Option<u32>,
    /// Array layers / cubemap faces multiplier (1 for a plain 2D texture).
    pub layers: u32,
    /// World-space size of the surface this texture covers, in metres.
    /// Used with camera distance for desired-mip computation; `0.0`
    /// means "unknown", in which case distance alone drives the choice.
    pub world_size_m: f32,
    /// Pinned textures are never evicted (UI, skybox, ...).
    pub pinned: bool,
}

impl TextureDesc {
    pub fn new(id: u64, width: u32, height: u32, format: TextureFormat) -> Self {
        Self {
            id,
            name: String::new(),
            width,
            height,
            format,
            mip_levels: None,
            layers: 1,
            world_size_m: 0.0,
            pinned: false,
        }
    }

    /// Full mip-chain length for these dimensions (down to 1x1).
    pub fn full_chain_levels(width: u32, height: u32) -> u32 {
        let max_dim = width.max(height).max(1);
        32 - max_dim.leading_zeros() // floor(log2(max_dim)) + 1
    }

    pub fn levels(&self) -> u32 {
        self.mip_levels
            .unwrap_or_else(|| Self::full_chain_levels(self.width, self.height))
            .max(1)
    }

    pub fn validate(&self) -> Result<()> {
        let bad = |m: &str| Err(TexStreamError::InvalidDescriptor(m.to_string()));
        if self.width == 0 || self.height == 0 {
            return bad("width and height must be non-zero");
        }
        if self.layers == 0 {
            return bad("layers must be at least 1");
        }
        if let Some(levels) = self.mip_levels {
            if levels == 0 || levels > Self::full_chain_levels(self.width, self.height) {
                return bad("mip_levels outside the full chain for these dimensions");
            }
        }
        if self.world_size_m < 0.0 || !self.world_size_m.is_finite() {
            return bad("world_size_m must be finite and non-negative");
        }
        Ok(())
    }

    /// Dimensions of one mip level (each axis halved, clamped at 1).
    pub fn mip_dimensions(&self, level: u32) -> (u32, u32) {
        let shift = level.min(31);
        (
            (self.width >> shift).max(1),
            (self.height >> shift).max(1),
        )
    }

    /// Byte size of one mip level across all layers, with block
    /// rounding for compressed formats.
    pub fn mip_bytes(&self, level: u32) -> u64 {
        let (mut w, mut h) = self.mip_dimensions(level);
        if self.format.is_block_compressed() {
            w = w.div_ceil(4) * 4;
            h = h.div_ceil(4) * 4;
        }
        let bits = w as u64 * h as u64 * self.format.bits_per_texel();
        bits.div_ceil(8) * self.layers.max(1) as u64
    }

    /// Byte size of the whole chain.
    pub fn chain_bytes(&self) -> u64 {
        (0..self.levels()).map(|l| self.mip_bytes(l)).sum()
    }

    /// Byte size of the resident tail from `level` to the coarsest mip —
    /// what must be in VRAM to sample at `level`.
    pub fn tail_bytes(&self, level: u32) -> u64 {
        (level.min(self.levels())..self.levels())
            .map(|l| self.mip_bytes(l))
            .sum()
    }
}
