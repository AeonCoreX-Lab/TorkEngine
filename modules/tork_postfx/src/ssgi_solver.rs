//! SSGI solver: the real screen-space gather the descriptor in
//! [`crate::ssgi`] dispatches on GPU, implemented and tested on CPU
//! first so the shader has a ground truth to diff against.
//!
//! Method (own implementation, ideas from published work):
//! - Hemisphere rays around the surface normal, directions from a
//!   deterministic golden-spiral low-discrepancy set rotated per
//!   frame (the standard temporal-accumulation sampling pattern;
//!   cf. McGuire & Mara, "Efficient GPU Screen-Space Ray Tracing",
//!   JCGT 2014, for screen-space depth marching with a thickness
//!   window, and the SSGI description in Unreal Engine docs).
//! - Each ray marches in screen space; a hit is declared when the
//!   sampled linear depth is in front of the ray's depth by less
//!   than the thickness window. Hit colour is weighted by the
//!   cosine term and a distance falloff inside the gather radius.
//! - [`TemporalAccumulator`] blends frames with the descriptor's
//!   temporal weight; [`bilateral_denoise`] is the edge-aware blur
//!   (depth + normal weights, cf. Dammertz et al., "Edge-Avoiding
//!   À-Trous Wavelet Transform for Fast Global Illumination
//!   Filtering", HPG 2010) the denoise pass mirrors.
//!
//! Honest scope: screen-space only — light from off-screen or
//! occluded geometry is missed by construction. This is the CPU
//! ground truth; the GPU pass in `gpu/shaders/postfx.glsl` does the
//! composite stage today, the full ray-march shader port is queued
//! and no GPU run is claimed here.

use crate::ssgi::{SsgiError, SsgiParams};

/// View-space G-buffer the solver gathers from. Depth is linear
/// view depth (world units, larger = farther); normals are
/// view-space unit vectors; colour is linear HDR radiance.
#[derive(Debug, Clone)]
pub struct GBuffer {
    pub width: u32,
    pub height: u32,
    pub color: Vec<[f32; 3]>,
    pub depth: Vec<f32>,
    pub normal: Vec<[f32; 3]>,
}

impl GBuffer {
    pub fn new(
        width: u32,
        height: u32,
        color: Vec<[f32; 3]>,
        depth: Vec<f32>,
        normal: Vec<[f32; 3]>,
    ) -> Result<GBuffer, SsgiError> {
        let n = (width as usize).checked_mul(height as usize).unwrap_or(0);
        if width == 0 || height == 0 || color.len() != n || depth.len() != n || normal.len() != n {
            return Err(SsgiError::InvalidSize { width, height });
        }
        Ok(GBuffer { width, height, color, depth, normal })
    }
}

/// Solver geometry knobs the descriptor does not carry.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SolverConfig {
    /// Screen pixels per world unit at depth 1 (projection scale):
    /// converts the world gather radius into a screen march length.
    pub pixels_per_unit: f32,
}

impl Default for SolverConfig {
    fn default() -> Self {
        SolverConfig { pixels_per_unit: 256.0 }
    }
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 1e-8 { [v[0] / l, v[1] / l, v[2] / l] } else { [0.0, 0.0, 1.0] }
}

fn tangent_basis(n: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let a = if n[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let t = normalize([
        a[1] * n[2] - a[2] * n[1],
        a[2] * n[0] - a[0] * n[2],
        a[0] * n[1] - a[1] * n[0],
    ]);
    let b = [
        n[1] * t[2] - n[2] * t[1],
        n[2] * t[0] - n[0] * t[2],
        n[0] * t[1] - n[1] * t[0],
    ];
    (t, b)
}

/// Deterministic hemisphere direction `i` of `count`, rotated by a
/// per-frame golden-angle offset so temporal accumulation fills in
/// new directions each frame instead of repeating the same set.
fn hemisphere_dir(i: u32, count: u32, frame: u32, n: [f32; 3]) -> [f32; 3] {
    let golden = 2.399_963_2f32;
    let u = (i as f32 + 0.5) / count as f32;
    let phi = golden * i as f32 + golden * frame as f32;
    let cos_t = 1.0 - u; // cosine-weighted: denser near the normal
    let sin_t = (1.0 - cos_t * cos_t).max(0.0).sqrt();
    let local = [sin_t * phi.cos(), sin_t * phi.sin(), cos_t];
    let (t, b) = tangent_basis(n);
    normalize([
        t[0] * local[0] + b[0] * local[1] + n[0] * local[2],
        t[1] * local[0] + b[1] * local[1] + n[1] * local[2],
        t[2] * local[0] + b[2] * local[1] + n[2] * local[2],
    ])
}

/// Solve one frame of SSGI irradiance (linear RGB per pixel).
pub fn solve(
    g: &GBuffer,
    params: &SsgiParams,
    cfg: &SolverConfig,
    frame_index: u32,
) -> Result<Vec<[f32; 3]>, SsgiError> {
    params.validate()?;
    if !cfg.pixels_per_unit.is_finite() || cfg.pixels_per_unit <= 0.0 {
        return Err(SsgiError::InvalidParam { field: "pixels_per_unit", value: cfg.pixels_per_unit });
    }
    let (w, h) = (g.width as i32, g.height as i32);
    let mut out = vec![[0.0f32; 3]; (w * h) as usize];
    let step_world = params.radius / params.steps_per_ray as f32;
    for y in 0..h {
        for x in 0..w {
            let idx = (y * w + x) as usize;
            let depth = g.depth[idx];
            if !depth.is_finite() || depth <= 0.0 {
                continue; // sky / background: no bounce gathered
            }
            let n = normalize(g.normal[idx]);
            // Screen march length for the world radius at this depth.
            let radius_px = (params.radius * cfg.pixels_per_unit / depth).max(1.0);
            let step_px = radius_px / params.steps_per_ray as f32;
            let mut acc = [0.0f32; 3];
            let mut weight_sum = 0.0f32;
            for r in 0..params.rays_per_pixel {
                let dir = hemisphere_dir(r, params.rays_per_pixel, frame_index, n);
                let cos_term = (dir[0] * n[0] + dir[1] * n[1] + dir[2] * n[2]).max(0.0);
                if cos_term <= 0.0 {
                    continue;
                }
                weight_sum += cos_term;
                // March; skip the first step so a surface does not
                // immediately hit itself.
                for s in 2..=params.steps_per_ray {
                    let dist = step_world * s as f32;
                    let px = x as f32 + dir[0] * step_px * s as f32;
                    let py = y as f32 - dir[1] * step_px * s as f32;
                    let (sx, sy) = (px.round() as i32, py.round() as i32);
                    if sx < 0 || sy < 0 || sx >= w || sy >= h {
                        break;
                    }
                    let sidx = (sy * w + sx) as usize;
                    let sample_depth = g.depth[sidx];
                    if !sample_depth.is_finite() || sample_depth <= 0.0 {
                        continue;
                    }
                    // Ray depth: view depth grows as the ray travels
                    // away from the camera (dir.z < 0 in view space
                    // points into the screen; accept either sign by
                    // using the geometric offset along -z).
                    let ray_depth = depth - dir[2] * dist;
                    let behind = ray_depth - sample_depth;
                    if behind > 0.0 && behind < params.thickness {
                        let falloff = 1.0 - dist / params.radius;
                        let wgt = cos_term * falloff.max(0.0);
                        for ch in 0..3 {
                            acc[ch] += g.color[sidx][ch] * wgt;
                        }
                        break;
                    }
                }
            }
            if weight_sum > 0.0 {
                for ch in 0..3 {
                    out[idx][ch] = acc[ch] / weight_sum * params.intensity;
                }
            }
        }
    }
    Ok(out)
}

/// Temporal accumulation of solver frames (exponential moving
/// average with the descriptor's weight; reset on resize/cut).
#[derive(Debug, Clone)]
pub struct TemporalAccumulator {
    width: u32,
    height: u32,
    history: Vec<[f32; 3]>,
    frames: u32,
}

impl TemporalAccumulator {
    pub fn new(width: u32, height: u32) -> TemporalAccumulator {
        TemporalAccumulator {
            width,
            height,
            history: vec![[0.0; 3]; (width as usize) * (height as usize)],
            frames: 0,
        }
    }

    pub fn reset(&mut self) {
        self.frames = 0;
        for p in &mut self.history {
            *p = [0.0; 3];
        }
    }

    /// Blend `frame` into history; returns the accumulated image.
    /// A size mismatch resets history to the new size.
    pub fn accumulate(
        &mut self,
        frame: &[[f32; 3]],
        width: u32,
        height: u32,
        temporal_weight: f32,
    ) -> &[[f32; 3]] {
        if width != self.width || height != self.height || frame.len() != self.history.len() {
            *self = TemporalAccumulator::new(width, height);
        }
        let w = if self.frames == 0 { 0.0 } else { temporal_weight.clamp(0.0, 0.999) };
        for (hist, cur) in self.history.iter_mut().zip(frame.iter()) {
            for ch in 0..3 {
                hist[ch] = hist[ch] * w + cur[ch] * (1.0 - w);
            }
        }
        self.frames += 1;
        &self.history
    }

    pub fn frames(&self) -> u32 {
        self.frames
    }
}

/// Edge-aware denoise: bilateral blur weighted by depth and normal
/// similarity so bounce light does not bleed across silhouettes.
pub fn bilateral_denoise(
    img: &[[f32; 3]],
    g: &GBuffer,
    radius_px: u32,
) -> Result<Vec<[f32; 3]>, SsgiError> {
    if img.len() != (g.width as usize) * (g.height as usize) {
        return Err(SsgiError::InvalidSize { width: g.width, height: g.height });
    }
    if radius_px == 0 {
        return Ok(img.to_vec());
    }
    let (w, h) = (g.width as i32, g.height as i32);
    let r = radius_px as i32;
    let mut out = vec![[0.0f32; 3]; img.len()];
    for y in 0..h {
        for x in 0..w {
            let idx = (y * w + x) as usize;
            let (d0, n0) = (g.depth[idx], normalize(g.normal[idx]));
            let mut acc = [0.0f32; 3];
            let mut wsum = 0.0f32;
            for dy in -r..=r {
                for dx in -r..=r {
                    let (sx, sy) = (x + dx, y + dy);
                    if sx < 0 || sy < 0 || sx >= w || sy >= h {
                        continue;
                    }
                    let sidx = (sy * w + sx) as usize;
                    let spatial = 1.0 / (1.0 + (dx * dx + dy * dy) as f32);
                    let depth_w = (-((g.depth[sidx] - d0).abs()) * 8.0).exp();
                    let sn = normalize(g.normal[sidx]);
                    let normal_w = (sn[0] * n0[0] + sn[1] * n0[1] + sn[2] * n0[2]).max(0.0).powi(8);
                    let wgt = spatial * depth_w * normal_w;
                    wsum += wgt;
                    for ch in 0..3 {
                        acc[ch] += img[sidx][ch] * wgt;
                    }
                }
            }
            if wsum > 0.0 {
                for ch in 0..3 {
                    out[idx][ch] = acc[ch] / wsum;
                }
            }
        }
    }
    Ok(out)
}
