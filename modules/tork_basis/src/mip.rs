//! Mip-chain geometry and byte sizing.
//!
//! One place owns the arithmetic every other module needs: level
//! dimensions, full-chain length, and how many bytes a level of a
//! given format occupies (block rounding included, layers/faces/
//! depth slices multiplied in).

use crate::format::GpuFormat;

/// Dimensions of mip `level` of a `width`x`height`x`depth` texture.
/// Each axis halves (floor) per level, clamped at 1; a 0 axis (1D/2D
/// texture) stays 0.
pub fn level_dimensions(width: u32, height: u32, depth: u32, level: u32) -> (u32, u32, u32) {
    let axis = |v: u32| {
        if v == 0 {
            0
        } else {
            (v >> level.min(31)).max(1)
        }
    };
    (axis(width), axis(height), axis(depth))
}

/// Levels in a complete mip chain down to 1x1(x1).
pub fn full_chain_levels(width: u32, height: u32, depth: u32) -> u32 {
    let max_dim = width.max(height).max(depth);
    if max_dim == 0 {
        0
    } else {
        32 - max_dim.leading_zeros()
    }
}

/// Bytes of one image (one layer, one face) at one mip level.
/// Depth slices multiply in; block formats round each axis up to
/// whole blocks. Returns `None` on arithmetic overflow.
pub fn level_image_bytes(
    format: GpuFormat,
    width: u32,
    height: u32,
    depth: u32,
    level: u32,
) -> Option<u64> {
    let (w, h, d) = level_dimensions(width, height, depth, level);
    let (bw, bh) = format.block_extent();
    let blocks_x = (w as u64).div_ceil(bw as u64);
    let blocks_y = (h.max(1) as u64).div_ceil(bh as u64);
    blocks_x
        .checked_mul(blocks_y)?
        .checked_mul(d.max(1) as u64)?
        .checked_mul(format.block_bytes() as u64)
}

/// Bytes of a whole stored level: every layer and face.
pub fn level_bytes(
    format: GpuFormat,
    width: u32,
    height: u32,
    depth: u32,
    layers: u32,
    faces: u32,
    level: u32,
) -> Option<u64> {
    level_image_bytes(format, width, height, depth, level)?
        .checked_mul(layers.max(1) as u64)?
        .checked_mul(faces.max(1) as u64)
}

/// Per-level byte sizes for `levels` levels, largest first.
pub fn chain_bytes(
    format: GpuFormat,
    width: u32,
    height: u32,
    depth: u32,
    layers: u32,
    faces: u32,
    levels: u32,
) -> Option<Vec<u64>> {
    (0..levels)
        .map(|l| level_bytes(format, width, height, depth, layers, faces, l))
        .collect()
}

/// Total GPU-resident bytes of a mip chain in `format`.
pub fn chain_total_bytes(
    format: GpuFormat,
    width: u32,
    height: u32,
    depth: u32,
    layers: u32,
    faces: u32,
    levels: u32,
) -> Option<u64> {
    chain_bytes(format, width, height, depth, layers, faces, levels)?
        .into_iter()
        .try_fold(0u64, |acc, n| acc.checked_add(n))
}

/// `mipPadding` alignment for an un-supercompressed level: the KTX2
/// spec aligns each level to `lcm(texelBlockSize, 4)`.
pub fn level_alignment(texel_block_bytes: u32) -> u64 {
    fn gcd(a: u64, b: u64) -> u64 {
        if b == 0 { a } else { gcd(b, a % b) }
    }
    let t = texel_block_bytes.max(1) as u64;
    t / gcd(t, 4) * 4
}

/// Round `offset` up to `alignment` (a power-of-two-friendly helper;
/// alignment here is small and not always a power of two).
pub fn align_up(offset: u64, alignment: u64) -> u64 {
    if alignment <= 1 {
        offset
    } else {
        offset.div_ceil(alignment) * alignment
    }
}
