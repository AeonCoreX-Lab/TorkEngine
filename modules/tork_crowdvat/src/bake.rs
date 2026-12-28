//! VAT baking: skeleton-animation frames -> vertex animation
//! texture data (the producer side of [`crate::vat`]).
//!
//! Input is already-skinned vertex data: for every animation frame,
//! one position (and optionally one normal) per vertex, in the
//! same vertex order every frame. That is exactly what an importer
//! gets from sampling a skeleton pose per frame and skinning the
//! mesh on the CPU, or what a GPU skinning pass writes to a buffer.
//! This module owns the encode contract the GPU bake shader
//! (`gpu/shaders/vat_bake.glsl`) and the playback deform shader
//! (`gpu/shaders/vat_deform.glsl`) share:
//!
//! - Texture columns are vertices, rows are frames (the
//!   [`crate::vat::VatClip`] layout).
//! - Position texel: normalised position in `rgb`, `1.0` in `a`
//!   (alpha is the validity flag: unwritten texels stay `0`).
//!   Normalisation uses the clip bounds over *all* frames, so a
//!   texel decodes through [`crate::vat::VatClip::decode_position`]
//!   with no per-frame state. Bounds are padded by
//!   [`BOUNDS_PAD_FRACTION`] of the extent (min
//!   [`BOUNDS_PAD_MIN_M`]) so extreme vertices never sit exactly on
//!   the 0/1 quantisation edge of an 8/16-bit texture.
//! - Normal texel: `normal * 0.5 + 0.5` in `rgb`, `1.0` in `a`;
//!   decode is `texel * 2 - 1`, renormalised.
//!
//! The CPU encoder here is the ground truth; the compute shader
//! performs the identical per-texel math on the GPU from a storage
//! buffer of raw frames, which is what makes baking a long clip
//! cheap. Quantisation error for a chosen storage format is
//! computed, not guessed: [`VatBakePlan::max_quantisation_error_m`].

use crate::vat::VatClip;

/// Fraction of the clip extent added as padding on each side of
/// the position bounds before normalisation.
pub const BOUNDS_PAD_FRACTION: f32 = 0.01;
/// Minimum absolute padding per side, metres. Keeps a clip whose
/// vertices barely move (idle breathing) from collapsing the
/// normalisation range to nothing.
pub const BOUNDS_PAD_MIN_M: f32 = 0.001;

/// Why a bake was rejected. Baking never silently truncates: a
/// frame/vertex mismatch would corrupt every later frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BakeError {
    /// Zero vertices or zero frames.
    Empty,
    /// `positions.len() != vertex_count * frame_count` (or the
    /// normals slice, when present, disagrees).
    LengthMismatch { expected: usize, got: usize },
    /// A position or normal component is NaN or infinite; the
    /// index is into the offending slice.
    NonFinite { index: usize },
    /// Texture would exceed the caller's dimension cap (the GPU
    /// `maxImageDimension2D` the renderer reports).
    TextureTooLarge { width: u32, height: u32, cap: u32 },
}

/// Everything the encoder/shader/playback need, computed once.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VatBakePlan {
    pub vertex_count: u32,
    pub frame_count: u32,
    /// Padded bounds actually used for normalisation.
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
}

impl VatBakePlan {
    /// Plan a bake from raw frames. `positions` is
    /// frame-major: `positions[frame * vertex_count + vertex]`.
    /// `max_texture_dim` is the renderer's 2D texture cap; pass
    /// `u32::MAX` when unknown (the GPU bake then fails at texture
    /// creation instead of here, which is worse — pass the cap).
    pub fn plan(
        positions: &[[f32; 3]],
        vertex_count: u32,
        frame_count: u32,
        max_texture_dim: u32,
    ) -> Result<Self, BakeError> {
        if vertex_count == 0 || frame_count == 0 {
            return Err(BakeError::Empty);
        }
        let expected = vertex_count as usize * frame_count as usize;
        if positions.len() != expected {
            return Err(BakeError::LengthMismatch {
                expected,
                got: positions.len(),
            });
        }
        if vertex_count > max_texture_dim || frame_count > max_texture_dim {
            return Err(BakeError::TextureTooLarge {
                width: vertex_count,
                height: frame_count,
                cap: max_texture_dim,
            });
        }
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for (i, p) in positions.iter().enumerate() {
            for axis in 0..3 {
                if !p[axis].is_finite() {
                    return Err(BakeError::NonFinite { index: i });
                }
                min[axis] = min[axis].min(p[axis]);
                max[axis] = max[axis].max(p[axis]);
            }
        }
        for axis in 0..3 {
            let extent = max[axis] - min[axis];
            let pad = (extent * BOUNDS_PAD_FRACTION).max(BOUNDS_PAD_MIN_M);
            min[axis] -= pad;
            max[axis] += pad;
        }
        Ok(Self {
            vertex_count,
            frame_count,
            bounds_min: min,
            bounds_max: max,
        })
    }

    /// The playback clip descriptor matching this bake.
    pub fn clip(&self, fps: f32, looping: bool) -> VatClip {
        VatClip {
            frame_count: self.frame_count,
            fps,
            looping,
            bounds_min: self.bounds_min,
            bounds_max: self.bounds_max,
            texture_width: self.vertex_count,
            texture_height: self.frame_count,
        }
    }

    /// Normalise one position into a texel (the exact math
    /// `vat_bake.glsl` performs per invocation).
    pub fn encode_position(&self, p: [f32; 3]) -> [f32; 4] {
        let mut out = [0.0; 4];
        for axis in 0..3 {
            let extent = self.bounds_max[axis] - self.bounds_min[axis];
            out[axis] = if extent > 0.0 {
                ((p[axis] - self.bounds_min[axis]) / extent).clamp(0.0, 1.0)
            } else {
                0.5
            };
        }
        out[3] = 1.0;
        out
    }

    /// Encode one normal into a texel. Zero normals encode as
    /// straight up rather than NaN; importers should fix their
    /// data, but a bake must not poison the whole texture.
    pub fn encode_normal(&self, n: [f32; 3]) -> [f32; 4] {
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        let unit = if len > 1e-12 {
            [n[0] / len, n[1] / len, n[2] / len]
        } else {
            [0.0, 1.0, 0.0]
        };
        [
            unit[0] * 0.5 + 0.5,
            unit[1] * 0.5 + 0.5,
            unit[2] * 0.5 + 0.5,
            1.0,
        ]
    }

    /// Encode every frame into texels, row-major
    /// (`texels[frame * vertex_count + vertex]`), ready to upload
    /// or to compare against the GPU bake readback.
    pub fn encode_positions(&self, positions: &[[f32; 3]]) -> Vec<[f32; 4]> {
        positions.iter().map(|p| self.encode_position(*p)).collect()
    }

    pub fn encode_normals(&self, normals: &[[f32; 3]]) -> Vec<[f32; 4]> {
        normals.iter().map(|n| self.encode_normal(*n)).collect()
    }

    /// Worst-case position error, metres, when the normalised
    /// texel is stored with `bits_per_channel` of precision
    /// (8 = RGBA8, 16 = RGBA16F-ish mantissa is not uniform, so
    /// treat 16 as the UNORM16 bound). Half a quantisation step of
    /// the largest axis extent.
    pub fn max_quantisation_error_m(&self, bits_per_channel: u32) -> f32 {
        let levels = (1u64 << bits_per_channel.min(31)) as f32 - 1.0;
        let extent = (0..3)
            .map(|axis| self.bounds_max[axis] - self.bounds_min[axis])
            .fold(0.0f32, f32::max);
        if levels > 0.0 {
            extent / levels * 0.5
        } else {
            extent
        }
    }

    /// Packed `vec4` storage-buffer layout the GPU bake reads:
    /// positions then normals, each `xyz, 1`. One buffer, two
    /// regions, so the shader needs a single binding.
    pub fn pack_frames(
        &self,
        positions: &[[f32; 3]],
        normals: Option<&[[f32; 3]]>,
    ) -> Result<Vec<[f32; 4]>, BakeError> {
        let expected = self.vertex_count as usize * self.frame_count as usize;
        if positions.len() != expected {
            return Err(BakeError::LengthMismatch {
                expected,
                got: positions.len(),
            });
        }
        if let Some(n) = normals {
            if n.len() != expected {
                return Err(BakeError::LengthMismatch {
                    expected,
                    got: n.len(),
                });
            }
        }
        let mut packed = Vec::with_capacity(expected * if normals.is_some() { 2 } else { 1 });
        for p in positions {
            packed.push([p[0], p[1], p[2], 1.0]);
        }
        if let Some(n) = normals {
            for v in n {
                packed.push([v[0], v[1], v[2], 1.0]);
            }
        }
        Ok(packed)
    }
}

/// Decode a normal texel back to a unit normal (playback side).
pub fn decode_normal(texel: [f32; 4]) -> [f32; 3] {
    let n = [
        texel[0] * 2.0 - 1.0,
        texel[1] * 2.0 - 1.0,
        texel[2] * 2.0 - 1.0,
    ];
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if len > 1e-12 {
        [n[0] / len, n[1] / len, n[2] / len]
    } else {
        [0.0, 1.0, 0.0]
    }
}
