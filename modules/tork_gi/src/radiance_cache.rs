//! Level 1 of the two-level Brixelizer GI cache: the world-space
//! radiance cache.
//!
//! The SDF brick grid carries no outgoing-radiance information a
//! ray hit can shade from in the general case (in the FidelityFX
//! design the distance field has no material at all; here bricks
//! do carry albedo/emissive, but not the previous frame's
//! direct-plus-indirect lighting). So, following the published Brixelizer
//! GI / GI-1.0 structure, outgoing radiance is cached separately:
//! each allocated SDF brick owns a 4x4x4 block of radiance texels
//! (half the 8x8x8 SDF resolution per axis, exactly the ratio the
//! FidelityFX manual documents), populated by injecting samples
//! of the previous frame's lit output at their world positions.
//! Injecting direct lighting only gives one diffuse bounce;
//! injecting the composited output gives multi-bounce feedback,
//! because last frame's indirect term is already inside the
//! cached radiance.
//!
//! Each texel stores radiance plus a validity in `[0, 1]` that
//! rises as samples land and decays when they stop, so stale
//! radiance from moved geometry fades instead of sticking.
//! Sampling is trilinear over texel centres, renormalised by
//! validity: a half-valid neighbourhood returns its best estimate
//! plus a confidence the caller blends against a material
//! fallback, instead of silently darkening.
//!
//! Own implementation from the published technique; no external
//! code. The GPU twin is `gpu/shaders/gi_brixel_inject.glsl` +
//! `gi_brixel_cache_update.glsl` over the packed layout in
//! `brixel_gpu_layout`.

use crate::brick::BrickGrid;
use crate::brick_map::BrickMap;
use crate::math::Vec3;
use std::collections::BTreeMap;

/// Radiance texels per brick edge (half the SDF brick edge).
pub const CACHE_EDGE: usize = 4;
/// Radiance texels per brick.
pub const CACHE_TEXELS: usize = CACHE_EDGE * CACHE_EDGE * CACHE_EDGE;

fn texel_index(x: usize, y: usize, z: usize) -> usize {
    (z * CACHE_EDGE + y) * CACHE_EDGE + x
}

/// One injection sample: a world-space surface point and the
/// outgoing radiance observed there (previous frame's lit
/// output, direct-only or composited — the caller's choice
/// decides one-bounce vs multi-bounce, as in GI-1.0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RadianceSample {
    pub position: Vec3,
    pub radiance: Vec3,
}

/// Outcome counters for one injection batch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InjectStats {
    pub accepted: usize,
    /// Position outside the cache grid entirely.
    pub rejected_outside: usize,
    /// Inside the grid but in a brick with no SDF allocation
    /// (empty space caches nothing — the sparsity contract).
    pub rejected_unallocated: usize,
    /// Non-finite position/radiance.
    pub rejected_invalid: usize,
    /// Distinct texels that received at least one sample.
    pub texels_touched: usize,
}

/// Sparse per-brick radiance cache (level 1).
#[derive(Clone, Debug)]
pub struct RadianceCache {
    map: BrickMap,
    /// Per slot: 64 texels of (radiance, validity).
    texels: Vec<[(Vec3, f32); CACHE_TEXELS]>,
}

impl RadianceCache {
    pub fn from_grid(grid: &BrickGrid) -> Self {
        Self::from_map(BrickMap::from_grid(grid))
    }

    pub fn from_map(map: BrickMap) -> Self {
        let texels = vec![[(Vec3::ZERO, 0.0); CACHE_TEXELS]; map.allocated_bricks()];
        Self { map, texels }
    }

    pub fn map(&self) -> &BrickMap {
        &self.map
    }

    /// World-space edge of one cache texel (two SDF voxels).
    pub fn texel_world(&self) -> f32 {
        self.map.brick_world() / CACHE_EDGE as f32
    }

    /// Reconcile with a rebuilt brick grid (dynamic geometry):
    /// texels of bricks that stay allocated are preserved,
    /// removed bricks drop their radiance, new bricks start
    /// invalid. This is the CPU form of the FidelityFX
    /// clear-invalidated-bricks pass.
    pub fn sync_to_grid(&mut self, grid: &BrickGrid) {
        let new_map = BrickMap::from_grid(grid);
        if new_map == self.map {
            return;
        }
        let mut texels = vec![[(Vec3::ZERO, 0.0); CACHE_TEXELS]; new_map.allocated_bricks()];
        for (slot, coord) in new_map.coords().iter().enumerate() {
            if let Some(old) = self.map.slot_of(*coord) {
                texels[slot] = self.texels[old];
            }
        }
        self.map = new_map;
        self.texels = texels;
    }

    /// Inject a batch of previous-frame radiance samples.
    /// Samples landing in one texel are averaged first, then the
    /// texel blends toward that average by `blend` (a texel with
    /// no validity takes the average outright, so a newly visible
    /// surface lights in one frame instead of fading in).
    /// Validity rises toward 1 by the same factor.
    pub fn inject(&mut self, samples: &[RadianceSample], blend: f32) -> InjectStats {
        let blend = blend.clamp(0.01, 1.0);
        let mut stats = InjectStats::default();
        // (slot, texel) -> (radiance sum, count); BTreeMap for
        // deterministic application order.
        let mut accum: BTreeMap<(usize, usize), (Vec3, u32)> = BTreeMap::new();
        for sample in samples {
            let p = sample.position;
            let l = sample.radiance;
            if !(p.x.is_finite()
                && p.y.is_finite()
                && p.z.is_finite()
                && l.x.is_finite()
                && l.y.is_finite()
                && l.z.is_finite())
            {
                stats.rejected_invalid += 1;
                continue;
            }
            let Some(coord) = self.map.brick_coord_of(p) else {
                stats.rejected_outside += 1;
                continue;
            };
            let Some(slot) = self.map.slot_of(coord) else {
                stats.rejected_unallocated += 1;
                continue;
            };
            let local = self.local_texel(p, coord);
            let entry = accum.entry((slot, local)).or_insert((Vec3::ZERO, 0));
            entry.0 = entry.0 + l.clamp_min(0.0);
            entry.1 += 1;
            stats.accepted += 1;
        }
        stats.texels_touched = accum.len();
        for ((slot, local), (sum, count)) in accum {
            let average = sum * (1.0 / count as f32);
            let texel = &mut self.texels[slot][local];
            if texel.1 <= 0.0 {
                texel.0 = average;
                texel.1 = blend;
            } else {
                texel.0 = texel.0 + (average - texel.0) * blend;
                texel.1 += (1.0 - texel.1) * blend;
            }
        }
        stats
    }

    /// Fade every texel's validity by `factor` (call once per
    /// frame before injection): surfaces nobody injects any more
    /// — moved away, occluded, unlit — lose confidence and
    /// sampling blends back to the material fallback instead of
    /// glowing forever.
    pub fn decay(&mut self, factor: f32) {
        let factor = factor.clamp(0.0, 1.0);
        for brick in &mut self.texels {
            for texel in brick.iter_mut() {
                texel.1 *= factor;
            }
        }
    }

    /// Invalidate specific bricks (geometry moved/teleported):
    /// their texels reset to no radiance, no validity.
    pub fn clear_bricks(&mut self, coords: &[[i32; 3]]) {
        for coord in coords {
            if let Some(slot) = self.map.slot_of(*coord) {
                self.texels[slot] = [(Vec3::ZERO, 0.0); CACHE_TEXELS];
            }
        }
    }

    pub fn clear_all(&mut self) {
        self.texels.fill([(Vec3::ZERO, 0.0); CACHE_TEXELS]);
    }

    fn local_texel(&self, point: Vec3, brick_coord: [i32; 3]) -> usize {
        let brick_min = self.map.origin()
            + Vec3::new(
                brick_coord[0] as f32,
                brick_coord[1] as f32,
                brick_coord[2] as f32,
            ) * self.map.brick_world();
        let g = (point - brick_min) * (1.0 / self.texel_world());
        let x = (g.x.floor() as i32).clamp(0, CACHE_EDGE as i32 - 1) as usize;
        let y = (g.y.floor() as i32).clamp(0, CACHE_EDGE as i32 - 1) as usize;
        let z = (g.z.floor() as i32).clamp(0, CACHE_EDGE as i32 - 1) as usize;
        texel_index(x, y, z)
    }

    /// Raw texel of one brick slot (radiance, validity).
    pub fn texel(&self, slot: usize, local: usize) -> Option<(Vec3, f32)> {
        self.texels.get(slot)?.get(local).copied()
    }

    /// Trilinear sample with confidence: returns
    /// `(radiance, confidence)` where confidence is the
    /// validity-weighted coverage in `[0, 1]`, or `None` when no
    /// valid texel surrounds the point. Radiance is renormalised
    /// by the covered weight, so confidence — not darkness —
    /// carries the uncertainty.
    pub fn sample_with_confidence(&self, point: Vec3) -> Option<(Vec3, f32)> {
        if !(point.x.is_finite() && point.y.is_finite() && point.z.is_finite()) {
            return None;
        }
        // Continuous cache-texel coordinates; centres at
        // integer + 0.5 in grid space, hence the -0.5 (same
        // convention as BrickGrid::sample_sdf).
        let g = (point - self.map.origin()) * (1.0 / self.texel_world());
        let c = [g.x - 0.5, g.y - 0.5, g.z - 0.5];
        let base = [
            c[0].floor() as i32,
            c[1].floor() as i32,
            c[2].floor() as i32,
        ];
        let frac = [
            c[0] - base[0] as f32,
            c[1] - base[1] as f32,
            c[2] - base[2] as f32,
        ];
        let mut sum = Vec3::ZERO;
        let mut weight_sum = 0.0f32;
        // Confidence is the weighted validity of the texels
        // that actually hold data. Missing neighbours (empty
        // space, not yet injected) raise variance, not a bias
        // toward fallback: renormalised trilinear over the
        // valid subset is the estimate, and diluting it by
        // coverage would darken every brick edge in a grid
        // pattern.
        let mut valid_weight = 0.0f32;
        for dz in 0..2 {
            for dy in 0..2 {
                for dx in 0..2 {
                    let w = (if dx == 0 { 1.0 - frac[0] } else { frac[0] })
                        * (if dy == 0 { 1.0 - frac[1] } else { frac[1] })
                        * (if dz == 0 { 1.0 - frac[2] } else { frac[2] });
                    if w <= 0.0 {
                        continue;
                    }
                    let Some((radiance, validity)) =
                        self.texel_at(base[0] + dx, base[1] + dy, base[2] + dz)
                    else {
                        continue;
                    };
                    if validity > 1e-6 {
                        valid_weight += w;
                    }
                    let vw = w * validity;
                    sum = sum + radiance * vw;
                    weight_sum += vw;
                }
            }
        }
        if weight_sum <= 1e-6 || valid_weight <= 0.0 {
            return None;
        }
        Some((
            sum * (1.0 / weight_sum),
            (weight_sum / valid_weight).clamp(0.0, 1.0),
        ))
    }

    /// Trilinear radiance sample, `None` when uncached.
    pub fn sample(&self, point: Vec3) -> Option<Vec3> {
        self.sample_with_confidence(point).map(|(l, _)| l)
    }

    fn texel_at(&self, tx: i32, ty: i32, tz: i32) -> Option<(Vec3, f32)> {
        let e = CACHE_EDGE as i32;
        let brick = [tx.div_euclid(e), ty.div_euclid(e), tz.div_euclid(e)];
        let slot = self.map.slot_of(brick)?;
        let local = texel_index(
            tx.rem_euclid(e) as usize,
            ty.rem_euclid(e) as usize,
            tz.rem_euclid(e) as usize,
        );
        Some(self.texels[slot][local])
    }

    /// Texels with validity above `threshold`.
    pub fn valid_texels(&self, threshold: f32) -> usize {
        self.texels
            .iter()
            .flat_map(|brick| brick.iter())
            .filter(|texel| texel.1 > threshold)
            .count()
    }

    pub fn mean_validity(&self) -> f32 {
        let count = self.texels.len() * CACHE_TEXELS;
        if count == 0 {
            return 0.0;
        }
        let sum: f32 = self
            .texels
            .iter()
            .flat_map(|brick| brick.iter())
            .map(|texel| texel.1)
            .sum();
        sum / count as f32
    }

    /// Approximate heap bytes (16 bytes per texel packed).
    pub fn memory_bytes(&self) -> usize {
        self.texels.len() * CACHE_TEXELS * 16
    }

    /// Packed GPU form: one vec4 per texel `(radiance.rgb,
    /// validity)`, slot-major then texel order — the layout
    /// `gi_brixel_cache_update.glsl` maintains.
    pub fn pack_vec4s(&self) -> Vec<[f32; 4]> {
        let mut out = Vec::with_capacity(self.texels.len() * CACHE_TEXELS);
        for brick in &self.texels {
            for (radiance, validity) in brick {
                out.push([radiance.x, radiance.y, radiance.z, *validity]);
            }
        }
        out
    }
}
