//! Per-pixel temporal math: the contract
//! `shaders/temporal_upscale.glsl` implements on the GPU.
//! Every function here has a same-named, same-formula counterpart
//! in the shader; changing one without the other breaks the
//! contract test in `tests/temporal.rs`.

use super::{Rgb, TemporalConfig};
use crate::params::DepthConfig;
use std::f32::consts::PI;

/// Lanczos-2 kernel: `sinc(x) * sinc(x / 2)` for `|x| < 2`.
/// FSR's upsample stage uses a Lanczos resampling kernel centred
/// on the jittered sample position (AMD FSR2 manual, "Reproject
/// & accumulate"); the 4 taps per axis with non-zero weight are
/// what this core evaluates.
pub fn lanczos2(x: f32) -> f32 {
    let ax = x.abs();
    if ax >= 2.0 {
        return 0.0;
    }
    if ax < 1e-6 {
        return 1.0;
    }
    let px = PI * x;
    (px.sin() / px) * ((px * 0.5).sin() / (px * 0.5))
}

/// RGB -> YCoCg (Karis 2014 neighbourhood space: luma-aligned,
/// so the clamp box fits colours tighter than an RGB box).
pub fn rgb_to_ycocg(c: Rgb) -> Rgb {
    [
        0.25 * c[0] + 0.5 * c[1] + 0.25 * c[2],
        0.5 * (c[0] - c[2]),
        -0.25 * c[0] + 0.5 * c[1] - 0.25 * c[2],
    ]
}

/// YCoCg -> RGB, exact inverse of [`rgb_to_ycocg`].
pub fn ycocg_to_rgb(c: Rgb) -> Rgb {
    [
        c[0] + c[1] - c[2],
        c[0] + c[2],
        c[0] - c[1] - c[2],
    ]
}

pub fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Device depth in `[0, 1]` -> linear view depth (distance along
/// the view axis), honouring reverse-Z and infinite-far
/// conventions. Sky (far-plane depth) maps to the far distance,
/// or to `near * 1e6` with an infinite far plane, so depth
/// ratios stay finite.
pub fn linearize_depth(device_depth: f32, depth: &DepthConfig) -> f32 {
    let d = device_depth.clamp(0.0, 1.0);
    let cap = if depth.infinite_far {
        depth.near * 1.0e6
    } else {
        depth.far
    };
    // Endpoints exact: far-plane arithmetic otherwise loses the
    // near plane to cancellation (far - (far - near)).
    if depth.inverted && d >= 1.0 {
        return depth.near;
    }
    if !depth.inverted && d <= 0.0 {
        return depth.near;
    }
    if depth.inverted && d <= 0.0 {
        return if depth.infinite_far {
            depth.near * 1.0e6
        } else {
            depth.far
        };
    }
    if !depth.inverted && d >= 1.0 {
        return if depth.infinite_far {
            depth.near * 1.0e6
        } else {
            depth.far
        };
    }
    let z = if depth.inverted {
        if depth.infinite_far {
            depth.near / d.max(1e-6)
        } else {
            depth.near * depth.far / (depth.near + d * (depth.far - depth.near))
        }
    } else if depth.infinite_far {
        depth.near / (1.0 - d).max(1e-6)
    } else {
        depth.near * depth.far / (depth.far - d * (depth.far - depth.near))
    };
    z.min(cap)
}

/// How much reprojected history at linear depth `history` may be
/// trusted for a current pixel at linear depth `current`, in
/// `[0, 1]`. Own formulation of the Akeley-separation idea AMD's
/// depth-clip stage uses: surfaces separated by more than a
/// relative depth margin are distinct, so history from the other
/// surface is disoccluded content and must not accumulate.
/// Asymmetric on purpose — history nearer than current means an
/// occluder used to cover this pixel (reject hard); history
/// farther means only a gross mismatch is distrusted.
pub fn depth_confidence(current: f32, history: f32, config: &TemporalConfig) -> f32 {
    if !(current > 0.0 && history > 0.0 && current.is_finite() && history.is_finite()) {
        return 0.0;
    }
    let ratio = history / current;
    let near_factor = smoothstep(
        config.depth_near_full_reject_ratio,
        config.depth_near_start_ratio,
        ratio,
    );
    let far_factor = 1.0
        - smoothstep(
            config.depth_far_start_ratio,
            config.depth_far_full_reject_ratio,
            ratio,
        );
    near_factor.min(far_factor)
}

/// Remove camera jitter from a motion vector that includes it.
/// A jittered vector measures
/// `(prev + prev_jitter) - (cur + jitter)`, so the true
/// current -> previous vector is `mv + jitter - prev_jitter`.
pub fn corrected_motion_vector(
    mv: (f32, f32),
    jitter: (f32, f32),
    prev_jitter: (f32, f32),
    includes_jitter: bool,
) -> (f32, f32) {
    if includes_jitter {
        (
            mv.0 + jitter.0 - prev_jitter.0,
            mv.1 + jitter.1 - prev_jitter.1,
        )
    } else {
        mv
    }
}

fn clamp_texel(x: i32, y: i32, size: (u32, u32)) -> (usize, usize) {
    (
        x.clamp(0, size.0 as i32 - 1) as usize,
        y.clamp(0, size.1 as i32 - 1) as usize,
    )
}

/// Lanczos-2 upsample of the render-resolution colour at
/// jittered sample position `pos` (pixel-centre coordinates),
/// normalised by exposure and clamped to non-negative. Tap
/// indices clamp to the edge (replication); weights are
/// normalised by the full tap-weight sum so edges keep energy.
pub fn upsample_lanczos(
    color: &[Rgb],
    size: (u32, u32),
    pos: (f32, f32),
    exposure: f32,
) -> Rgb {
    let base = (pos.0.floor() as i32 - 1, pos.1.floor() as i32 - 1);
    let mut wx = [0.0f32; 4];
    let mut wy = [0.0f32; 4];
    for i in 0..4 {
        wx[i] = lanczos2(pos.0 - (base.0 + i as i32) as f32);
        wy[i] = lanczos2(pos.1 - (base.1 + i as i32) as f32);
    }
    upsample_lanczos_weighted(color, size, base, &wx, &wy, exposure)
}

/// [`upsample_lanczos`] with precomputed axis weights. The CPU
/// accumulator precomputes weights per output row/column (the
/// sample position is separable); values are identical, only
/// the redundant `sin` evaluations are removed. The shader
/// evaluates per invocation, where that redundancy is free.
pub fn upsample_lanczos_weighted(
    color: &[Rgb],
    size: (u32, u32),
    base: (i32, i32),
    wx: &[f32; 4],
    wy: &[f32; 4],
    exposure: f32,
) -> Rgb {
    let (base_x, base_y) = base;
    let sum_x: f32 = wx.iter().sum();
    let sum_y: f32 = wy.iter().sum();
    let inv_norm = 1.0 / (sum_x * sum_y * exposure);
    let mut acc = [0.0f32; 3];
    for j in 0..4 {
        for i in 0..4 {
            let (tx, ty) = clamp_texel(base_x + i as i32, base_y + j as i32, size);
            let c = color[ty * size.0 as usize + tx];
            let w = wx[i] * wy[j] * inv_norm;
            acc[0] += c[0] * w;
            acc[1] += c[1] * w;
            acc[2] += c[2] * w;
        }
    }
    [acc[0].max(0.0), acc[1].max(0.0), acc[2].max(0.0)]
}

/// Result of nearest-depth dilation over a 3x3 neighbourhood.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DilatedSample {
    /// Device depth of the nearest surface in the neighbourhood.
    pub depth: f32,
    /// Motion vector of that same texel (before scale).
    pub motion_vector: (f32, f32),
    /// 3x3 maximum of the reactive mask (0 when absent).
    pub reactive: f32,
    /// 3x3 maximum of the transparency mask (0 when absent).
    pub transparency: f32,
}

/// Dilate depth + motion vectors by nearest depth, and masks by
/// maximum, over the 3x3 neighbourhood of `centre`. This is the
/// own-code form of FSR's reconstruct & dilate stage: geometry
/// edges carry the foreground's depth and motion, so reprojection
/// at silhouettes follows the occluder instead of smearing the
/// background across it. Ties keep the centre texel.
pub fn dilated_sample(
    depth: &[f32],
    motion_vectors: &[(f32, f32)],
    reactive_mask: Option<&[f32]>,
    transparency_mask: Option<&[f32]>,
    size: (u32, u32),
    centre: (i32, i32),
    inverted_depth: bool,
) -> DilatedSample {
    let w = size.0 as usize;
    let (cx, cy) = clamp_texel(centre.0, centre.1, size);
    let centre_idx = cy * w + cx;
    let mut best_idx = centre_idx;
    let mut best_depth = depth[centre_idx];
    let mut reactive = 0.0f32;
    let mut transparency = 0.0f32;
    for dy in -1..=1 {
        for dx in -1..=1 {
            let (tx, ty) = clamp_texel(centre.0 + dx, centre.1 + dy, size);
            let idx = ty * w + tx;
            if let Some(mask) = reactive_mask {
                reactive = reactive.max(mask[idx]);
            }
            if let Some(mask) = transparency_mask {
                transparency = transparency.max(mask[idx]);
            }
            if dx == 0 && dy == 0 {
                continue;
            }
            let d = depth[idx];
            let nearer = if inverted_depth {
                d > best_depth
            } else {
                d < best_depth
            };
            if nearer {
                best_depth = d;
                best_idx = idx;
            }
        }
    }
    DilatedSample {
        depth: best_depth,
        motion_vector: motion_vectors[best_idx],
        reactive,
        transparency,
    }
}

/// YCoCg history-clamp box of the current frame's 3x3
/// neighbourhood around `centre`, exposure-normalised: the union
/// of Karis's min/max box and Salvi's variance box
/// (mean +/- gamma * sigma). The union matters at upscale
/// ratios, where a legitimate reconstructed value can sit
/// outside the variance box of render-resolution neighbours;
/// the min/max floor keeps it from being clipped for that
/// alone. A small relative epsilon keeps a uniform
/// neighbourhood from clamping history on float noise.
pub fn neighbourhood_box(
    color: &[Rgb],
    size: (u32, u32),
    centre: (i32, i32),
    exposure: f32,
    gamma: f32,
) -> (Rgb, Rgb) {
    let w = size.0 as usize;
    let mut mean = [0.0f32; 3];
    let mut mean_sq = [0.0f32; 3];
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for dy in -1..=1 {
        for dx in -1..=1 {
            let (tx, ty) = clamp_texel(centre.0 + dx, centre.1 + dy, size);
            let c = color[ty * w + tx];
            let y = rgb_to_ycocg([
                (c[0] / exposure).max(0.0),
                (c[1] / exposure).max(0.0),
                (c[2] / exposure).max(0.0),
            ]);
            for k in 0..3 {
                mean[k] += y[k];
                mean_sq[k] += y[k] * y[k];
                min[k] = min[k].min(y[k]);
                max[k] = max[k].max(y[k]);
            }
        }
    }
    let mut lo = [0.0f32; 3];
    let mut hi = [0.0f32; 3];
    for k in 0..3 {
        mean[k] /= 9.0;
        mean_sq[k] /= 9.0;
        let var = (mean_sq[k] - mean[k] * mean[k]).max(0.0);
        let extent = gamma * var.sqrt() + 1e-4 + 0.01 * mean[k].abs();
        lo[k] = (mean[k] - extent).min(min[k]);
        hi[k] = (mean[k] + extent).max(max[k]);
    }
    (lo, hi)
}

/// Clamp history colour into the neighbourhood box in YCoCg.
/// Returns the clamped colour and a normalised excess: how far
/// outside the box the history was, relative to box size. The
/// accumulator turns excess into reduced confidence, so history
/// that had to be dragged a long way (stale shading, missed
/// disocclusion) also blends less — Karis's anti-flicker
/// observation that clipped history should lose weight.
pub fn clamp_history(history: Rgb, lo: Rgb, hi: Rgb) -> (Rgb, f32) {
    let y = rgb_to_ycocg(history);
    let mut clamped = [0.0f32; 3];
    let mut excess_sq = 0.0f32;
    let mut extent_sq = 0.0f32;
    for k in 0..3 {
        clamped[k] = y[k].clamp(lo[k], hi[k]);
        let d = y[k] - clamped[k];
        excess_sq += d * d;
        let extent = hi[k] - lo[k];
        extent_sq += extent * extent;
    }
    let excess = (excess_sq / (extent_sq + 1e-12)).sqrt();
    let rgb = ycocg_to_rgb(clamped);
    (
        [rgb[0].max(0.0), rgb[1].max(0.0), rgb[2].max(0.0)],
        excess,
    )
}

/// Bilinear sample of an output-resolution image at pixel-centre
/// coordinates. Caller guarantees `pos` is inside
/// `[0, w-1] x [0, h-1]`; texel indices clamp defensively.
pub fn bilinear_sample(image: &[Rgb], size: (u32, u32), pos: (f32, f32)) -> Rgb {
    let x0 = pos.0.floor() as i32;
    let y0 = pos.1.floor() as i32;
    let fx = pos.0 - x0 as f32;
    let fy = pos.1 - y0 as f32;
    let w = size.0 as usize;
    let mut acc = [0.0f32; 3];
    for (dy, wy) in [(0, 1.0 - fy), (1, fy)] {
        for (dx, wx) in [(0, 1.0 - fx), (1, fx)] {
            let (tx, ty) = clamp_texel(x0 + dx, y0 + dy, size);
            let c = image[ty * w + tx];
            let weight = wx * wy;
            acc[0] += c[0] * weight;
            acc[1] += c[1] * weight;
            acc[2] += c[2] * weight;
        }
    }
    acc
}

/// Nearest texel index for a pixel-centre position.
pub fn nearest_texel(pos: (f32, f32), size: (u32, u32)) -> usize {
    let (tx, ty) = clamp_texel(pos.0.round() as i32, pos.1.round() as i32, size);
    ty * size.0 as usize + tx
}

/// Weight of this frame's sample for an output pixel: the
/// Lanczos-2 kernel value at the distance from the jittered
/// sample position to the nearest render texel centre, per
/// axis. A frame whose jitter lands a sample on the output
/// pixel contributes more than one whose nearest sample is half
/// a render texel away — this is what lets accumulation recover
/// detail above render resolution instead of averaging equally
/// blurred upsampled frames. In `[0.33, 1]` for jitter in
/// `[-0.5, 0.5)`.
pub fn sample_weight(jittered_pos: (f32, f32)) -> f32 {
    let dx = jittered_pos.0 - jittered_pos.0.round();
    let dy = jittered_pos.1 - jittered_pos.1.round();
    (lanczos2(dx) * lanczos2(dy)).clamp(0.0, 1.0)
}
