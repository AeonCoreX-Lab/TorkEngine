//! Level 2 of the two-level Brixelizer GI cache: the world-space
//! SH irradiance cache.
//!
//! Screen probes are view-dependent and short-lived; the diffuse
//! resolve needs a stable world-space field. Following the
//! published Brixelizer GI structure, each screen probe's
//! octahedral incoming radiance is projected to 2nd-order
//! spherical harmonics and emitted into the allocated SDF brick
//! the probe sits in, giving one SH record per brick. Records
//! then propagate into neighbouring bricks (filling bricks no
//! screen probe touched this frame — behind the camera, newly
//! disoccluded) and blend temporally with hysteresis, so the
//! field is stable under camera motion and survives probes
//! moving on. Resolve convolves the sampled SH with the surface
//! normal (`ShCoeffs::evaluate_irradiance`).
//!
//! Two deliberate deviations from the FidelityFX description,
//! both strictly more information-preserving: sampling is
//! trilinear over brick centres renormalised by validity
//! (FidelityFX resolves from the nearest brick SH), and
//! propagation is validity-weighted so a confident record is
//! never washed out by an empty neighbour. Leak behaviour is
//! therefore bounded by brick size, as with any per-brick cache:
//! a brick straddling a thin wall shares one record across it.
//! The screen-probe term itself (see `screen_probe`) is the
//! leak-resistant part of the design; this cache is the stable
//! world-space backing store.
//!
//! Own implementation from the published technique; no external
//! code. GPU twin: `gpu/shaders/gi_brixel_probe_project.glsl` +
//! `gi_brixel_irradiance_update.glsl` + `gi_brixel_resolve.glsl`.

use crate::brick::BrickGrid;
use crate::brick_map::BrickMap;
use crate::math::Vec3;
use crate::sh::{ShCoeffs, SH_COEFFS};
use std::collections::BTreeMap;

/// One brick's SH record plus its confidence.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BrickSh {
    pub sh: ShCoeffs,
    /// Confidence in `[0, 1]`: rises on emit, decays when no
    /// probe refreshes the brick, spreads (discounted) on
    /// propagation.
    pub validity: f32,
    /// Frames since the last direct emit into this brick.
    pub age_frames: u32,
}

/// Outcome counters for one emit batch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EmitStats {
    pub accepted: usize,
    pub rejected_outside: usize,
    pub rejected_unallocated: usize,
    pub rejected_invalid: usize,
    pub bricks_touched: usize,
}

/// Sparse per-brick SH irradiance cache (level 2).
#[derive(Clone, Debug)]
pub struct IrradianceCache {
    map: BrickMap,
    records: Vec<BrickSh>,
}

impl IrradianceCache {
    pub fn from_grid(grid: &BrickGrid) -> Self {
        Self::from_map(BrickMap::from_grid(grid))
    }

    pub fn from_map(map: BrickMap) -> Self {
        let records = vec![BrickSh::default(); map.allocated_bricks()];
        Self { map, records }
    }

    pub fn map(&self) -> &BrickMap {
        &self.map
    }

    /// Reconcile with a rebuilt brick grid, preserving records
    /// of bricks that stay allocated (see
    /// `RadianceCache::sync_to_grid`).
    pub fn sync_to_grid(&mut self, grid: &BrickGrid) {
        let new_map = BrickMap::from_grid(grid);
        if new_map == self.map {
            return;
        }
        let mut records = vec![BrickSh::default(); new_map.allocated_bricks()];
        for (slot, coord) in new_map.coords().iter().enumerate() {
            if let Some(old) = self.map.slot_of(*coord) {
                records[slot] = self.records[old];
            }
        }
        self.map = new_map;
        self.records = records;
    }

    /// Emit screen-probe SH records into their bricks. Probes
    /// landing in one brick are averaged first; the brick then
    /// blends toward that average keeping `hysteresis` of its
    /// history (a brick with no validity takes the average
    /// outright). Ages of untouched bricks increment.
    pub fn emit(&mut self, probes: &[(Vec3, ShCoeffs)], hysteresis: f32) -> EmitStats {
        let hysteresis = hysteresis.clamp(0.0, 0.98);
        let mut stats = EmitStats::default();
        let mut accum: BTreeMap<usize, (ShCoeffs, u32)> = BTreeMap::new();
        for (position, sh) in probes {
            if !(position.x.is_finite()
                && position.y.is_finite()
                && position.z.is_finite()
                && sh.is_finite())
            {
                stats.rejected_invalid += 1;
                continue;
            }
            let Some(coord) = self.map.brick_coord_of(*position) else {
                stats.rejected_outside += 1;
                continue;
            };
            let Some(slot) = self.map.slot_of(coord) else {
                stats.rejected_unallocated += 1;
                continue;
            };
            let entry = accum.entry(slot).or_insert((ShCoeffs::ZERO, 0));
            entry.0 = entry.0.plus(*sh);
            entry.1 += 1;
            stats.accepted += 1;
        }
        stats.bricks_touched = accum.len();
        for record in &mut self.records {
            record.age_frames = record.age_frames.saturating_add(1);
        }
        for (slot, (sum, count)) in accum {
            let average = sum.scale(1.0 / count as f32);
            let record = &mut self.records[slot];
            if record.validity <= 0.0 {
                // First measurement: full validity. Hysteresis
                // already smooths the value on later emits;
                // discounting validity too would double-dilute
                // measured light toward sky at resolve.
                record.sh = average;
                record.validity = 1.0;
            } else {
                record.sh = average.lerp(record.sh, hysteresis);
                record.validity += (1.0 - record.validity) * (1.0 - hysteresis);
            }
            record.age_frames = 0;
        }
        stats
    }

    /// Propagate records into neighbouring bricks: each brick
    /// blends toward the validity-weighted average of its six
    /// face neighbours. `fill` scales the blend for low-validity
    /// bricks (the disocclusion/behind-camera fill), `smoothing`
    /// the residual blend for confident bricks. Validity spreads
    /// at a 0.9 discount per hop, so propagated light is always
    /// marked less certain than measured light. Reads a snapshot:
    /// propagation moves one brick per call, never cascades
    /// across the whole grid in a frame.
    pub fn propagate(&mut self, fill: f32, smoothing: f32) {
        let fill = fill.clamp(0.0, 1.0);
        let smoothing = smoothing.clamp(0.0, 1.0);
        let snapshot = self.records.clone();
        for (slot, coord) in self.map.coords().iter().enumerate() {
            let mut sum = ShCoeffs::ZERO;
            let mut weight_sum = 0.0f32;
            for neighbour in BrickMap::neighbours(*coord) {
                if let Some(nslot) = self.map.slot_of(neighbour) {
                    let n = &snapshot[nslot];
                    if n.validity > 0.0 {
                        sum = sum.plus(n.sh.scale(n.validity));
                        weight_sum += n.validity;
                    }
                }
            }
            if weight_sum <= 1e-6 {
                continue;
            }
            let neighbour_average = sum.scale(1.0 / weight_sum);
            let neighbour_validity = (weight_sum / 6.0).clamp(0.0, 1.0);
            let record = &mut self.records[slot];
            let alpha =
                (fill * (1.0 - record.validity) + smoothing * record.validity).clamp(0.0, 1.0);
            if alpha <= 0.0 {
                continue;
            }
            record.sh = record.sh.lerp(neighbour_average, alpha);
            let spread = neighbour_validity * 0.9;
            if spread > record.validity {
                record.validity += (spread - record.validity) * alpha;
            }
        }
    }

    /// Fade validity (once per frame): bricks no probe refreshes
    /// eventually stop answering resolve queries, which fall
    /// back to background instead of stale light.
    pub fn decay(&mut self, factor: f32) {
        let factor = factor.clamp(0.0, 1.0);
        for record in &mut self.records {
            record.validity *= factor;
        }
    }

    pub fn clear_bricks(&mut self, coords: &[[i32; 3]]) {
        for coord in coords {
            if let Some(slot) = self.map.slot_of(*coord) {
                self.records[slot] = BrickSh::default();
            }
        }
    }

    pub fn clear_all(&mut self) {
        for record in &mut self.records {
            *record = BrickSh::default();
        }
    }

    pub fn record(&self, slot: usize) -> Option<&BrickSh> {
        self.records.get(slot)
    }

    /// Trilinear SH sample over brick centres, renormalised by
    /// validity, with the covered confidence. `None` when no
    /// valid record surrounds the point.
    pub fn sample_sh_with_confidence(&self, point: Vec3) -> Option<(ShCoeffs, f32)> {
        if !(point.x.is_finite() && point.y.is_finite() && point.z.is_finite()) {
            return None;
        }
        let g = (point - self.map.origin()) * (1.0 / self.map.brick_world());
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
        let mut sum = ShCoeffs::ZERO;
        let mut weight_sum = 0.0f32;
        // Confidence is the weighted validity of records that
        // hold data; missing neighbours must not dilute a
        // measured record toward sky in a brick-grid pattern
        // (see RadianceCache::sample_with_confidence).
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
                    let coord = [base[0] + dx, base[1] + dy, base[2] + dz];
                    let Some(slot) = self.map.slot_of(coord) else {
                        continue;
                    };
                    let record = &self.records[slot];
                    if record.validity > 1e-6 {
                        valid_weight += w;
                    }
                    let vw = w * record.validity;
                    sum = sum.plus(record.sh.scale(vw));
                    weight_sum += vw;
                }
            }
        }
        if weight_sum <= 1e-6 || valid_weight <= 0.0 {
            return None;
        }
        Some((
            sum.scale(1.0 / weight_sum),
            (weight_sum / valid_weight).clamp(0.0, 1.0),
        ))
    }

    /// Diffuse irradiance at a surface point: sampled SH
    /// convolved with the normal, blended toward `background`
    /// irradiance (`pi * background`) by the uncovered
    /// confidence, so uncached space answers sky, not black.
    pub fn sample_irradiance(&self, point: Vec3, normal: Vec3, background: Vec3) -> Vec3 {
        let sky = background.clamp_min(0.0) * std::f32::consts::PI;
        match self.sample_sh_with_confidence(point) {
            Some((sh, confidence)) => {
                let cached = sh.evaluate_irradiance(normal);
                sky + (cached - sky) * confidence
            }
            None => sky,
        }
    }

    pub fn valid_bricks(&self, threshold: f32) -> usize {
        self.records
            .iter()
            .filter(|record| record.validity > threshold)
            .count()
    }

    pub fn mean_validity(&self) -> f32 {
        if self.records.is_empty() {
            return 0.0;
        }
        self.records.iter().map(|r| r.validity).sum::<f32>() / self.records.len() as f32
    }

    /// Approximate heap bytes (9 vec4 per brick packed).
    pub fn memory_bytes(&self) -> usize {
        self.records.len() * SH_COEFFS * 16
    }

    /// Packed GPU form: 9 vec4 per brick, `(coeff.rgb, validity)`
    /// on coefficient 0 and `(coeff.rgb, 0)` elsewhere — the
    /// layout `gi_brixel_irradiance_update.glsl` maintains.
    pub fn pack_vec4s(&self) -> Vec<[f32; 4]> {
        let mut out = Vec::with_capacity(self.records.len() * SH_COEFFS);
        for record in &self.records {
            for (i, coeff) in record.sh.coeffs.iter().enumerate() {
                out.push([
                    coeff.x,
                    coeff.y,
                    coeff.z,
                    if i == 0 { record.validity } else { 0.0 },
                ]);
            }
        }
        out
    }
}
