//! Desired-mip computation from camera distance and screen coverage.
//!
//! The model is deliberately simple and documented, because the exact
//! ideal mip depends on projection, FOV and texel density data the
//! streamer does not own:
//!
//! - **Distance**: at or inside `base_distance_m` the full-resolution
//!   mip 0 is desired. Every doubling of distance beyond that drops one
//!   mip level: `mip = floor(log2(distance / base_distance))`. When the
//!   texture's world size is known, the base distance scales with it —
//!   a texture spread over a 100 m cliff stays sharp from further away
//!   than one on a 0.1 m prop.
//! - **Screen coverage**: if the surface covers fraction `c` of the
//!   screen, roughly `sqrt(c)` of the texture's linear resolution is
//!   visible, giving `mip = floor(log2(1 / sqrt(c)))`.
//! - The two estimates are combined by taking the *finer* (smaller) of
//!   them when both are available, then a quality `bias` is applied
//!   (negative = sharper) and the result is clamped to the chain.

use crate::texture::TextureDesc;

/// Tuning for desired-mip computation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MipPolicy {
    /// Distance at/below which mip 0 is desired for a texture whose
    /// world size is unknown (or 1 m).
    pub base_distance_m: f32,
    /// Quality bias in mip levels: -1 requests one level sharper,
    /// +1 one level coarser (saves VRAM).
    pub bias: i32,
    /// Never request finer than this level (e.g. cap at 1 on low-end
    /// devices to quarter the largest mip's cost).
    pub min_level: u32,
}

impl Default for MipPolicy {
    fn default() -> Self {
        Self { base_distance_m: 8.0, bias: 0, min_level: 0 }
    }
}

/// One observation of a texture this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Observation {
    pub texture: u64,
    pub distance_m: f32,
    /// Fraction of the screen the surface covers, `0.0..=1.0`;
    /// `None` if the renderer does not track it.
    pub screen_coverage: Option<f32>,
}

impl Observation {
    pub fn new(texture: u64, distance_m: f32) -> Self {
        Self { texture, distance_m, screen_coverage: None }
    }
    pub fn with_coverage(texture: u64, distance_m: f32, coverage: f32) -> Self {
        Self { texture, distance_m, screen_coverage: Some(coverage) }
    }
}

/// Desired mip from distance alone (before bias/clamping to the chain).
pub fn mip_for_distance(desc: &TextureDesc, distance_m: f32, policy: &MipPolicy) -> i32 {
    let world_scale = if desc.world_size_m > 0.0 { desc.world_size_m } else { 1.0 };
    let base = (policy.base_distance_m * world_scale).max(0.01);
    let ratio = (distance_m.max(0.0) / base).max(1.0);
    ratio.log2().floor() as i32
}

/// Desired mip from screen coverage alone.
pub fn mip_for_coverage(coverage: f32) -> i32 {
    let c = coverage.clamp(1e-6, 1.0);
    (1.0 / c.sqrt()).log2().floor() as i32
}

/// The desired (finest wanted) mip level for a texture under an
/// observation, clamped to `[policy.min_level, levels - 1]`.
pub fn desired_mip(desc: &TextureDesc, obs: &Observation, policy: &MipPolicy) -> u32 {
    let by_distance = mip_for_distance(desc, obs.distance_m, policy);
    let raw = match obs.screen_coverage {
        Some(c) => by_distance.min(mip_for_coverage(c)),
        None => by_distance,
    };
    let biased = raw + policy.bias;
    let max_level = desc.levels().saturating_sub(1) as i32;
    biased.clamp(policy.min_level as i32, max_level.max(policy.min_level as i32)) as u32
}
