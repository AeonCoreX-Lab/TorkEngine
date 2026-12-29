//! Region grass scatter: deterministic instances inside an
//! authored rectangle, filtered by slope, height and paint
//! layer — so painting a meadow layer is what grows the grass,
//! and painting rock/path over it clears it.
//!
//! Deterministic per (seed, candidate index): same region, same
//! instances, on every machine — cook-time friendly and diffable.

use crate::{Terrain, TerrainError};

#[derive(Clone, Debug)]
pub struct GrassRegion {
    /// World-space rectangle [min_x, min_z, max_x, max_z].
    pub rect: [f32; 4],
    /// Candidate instances per square world unit before filters.
    pub density: f32,
    pub seed: u64,
    /// Slope window in radians (0 = flat).
    pub min_slope: f32,
    pub max_slope: f32,
    pub min_height: f32,
    pub max_height: f32,
    /// Paint layer that must dominate-ish here, and its minimum
    /// bilinear weight. `None` = any paint.
    pub paint_layer: Option<usize>,
    pub min_paint_weight: f32,
    pub scale_range: [f32; 2],
    /// Hard cap on emitted instances (budget guard).
    pub max_instances: usize,
    /// Minimum spacing between accepted instances (0 = off).
    /// Enforced with a uniform hash grid, O(1) per candidate.
    pub min_spacing: f32,
}

impl Default for GrassRegion {
    fn default() -> Self {
        Self {
            rect: [0.0, 0.0, 10.0, 10.0],
            density: 4.0,
            seed: 1,
            min_slope: 0.0,
            max_slope: 0.6,
            min_height: f32::NEG_INFINITY,
            max_height: f32::INFINITY,
            paint_layer: None,
            min_paint_weight: 0.5,
            scale_range: [0.8, 1.25],
            max_instances: 100_000,
            min_spacing: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GrassInstance {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub scale: f32,
    pub rotation_y: f32,
    /// Variant pick 0..4 for blade/clump mesh selection.
    pub variant: u8,
}

fn hash01(seed: u64, index: u64, salt: u64) -> f32 {
    // SplitMix64 finaliser — stable across platforms/runs.
    let mut z = seed
        .wrapping_add(index.wrapping_mul(0x9E37_79B9_7F4A_7C15))
        .wrapping_add(salt.wrapping_mul(0xBF58_476D_1CE4_E5B9));
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 40) as f32 / (1u64 << 24) as f32
}

pub fn scatter_grass(
    terrain: &Terrain,
    region: &GrassRegion,
) -> Result<Vec<GrassInstance>, TerrainError> {
    let [min_x, min_z, max_x, max_z] = region.rect;
    if !region.rect.iter().all(|v| v.is_finite()) || max_x <= min_x || max_z <= min_z {
        return Err(TerrainError::BadGrassRect);
    }
    if !region.density.is_finite() || region.density < 0.0 {
        return Err(TerrainError::BadGrassDensity(region.density));
    }
    if let Some(layer) = region.paint_layer {
        if layer >= terrain.paint.layers() {
            return Err(TerrainError::BadLayer(layer));
        }
    }
    let area = (max_x - min_x) * (max_z - min_z);
    let candidates = (area * region.density).round() as usize;
    let hf = &terrain.heightfield;
    let mut out: Vec<GrassInstance> = Vec::new();
    // Spacing grid: cell = min_spacing, store accepted positions.
    let spacing = region.min_spacing.max(0.0);
    let mut grid: std::collections::HashMap<(i64, i64), Vec<[f32; 2]>> =
        std::collections::HashMap::new();

    for i in 0..candidates {
        if out.len() >= region.max_instances {
            break;
        }
        let idx = i as u64;
        let wx = min_x + hash01(region.seed, idx, 1) * (max_x - min_x);
        let wz = min_z + hash01(region.seed, idx, 2) * (max_z - min_z);
        if !hf.contains_world(wx, wz) {
            continue;
        }
        let height = hf.sample_height(wx, wz);
        if height < region.min_height || height > region.max_height {
            continue;
        }
        let slope = hf.slope_at_world(wx, wz);
        if slope < region.min_slope || slope > region.max_slope {
            continue;
        }
        if let Some(layer) = region.paint_layer {
            let [gx, gz] = hf.world_to_grid(wx, wz);
            if terrain.paint.sample_grid(gx, gz, layer) < region.min_paint_weight {
                continue;
            }
        }
        if spacing > 0.0 {
            let cell = ((wx / spacing).floor() as i64, (wz / spacing).floor() as i64);
            let mut too_close = false;
            for dx in -1..=1 {
                for dz in -1..=1 {
                    if let Some(points) = grid.get(&(cell.0 + dx, cell.1 + dz)) {
                        for p in points {
                            let d2 = (p[0] - wx).powi(2) + (p[1] - wz).powi(2);
                            if d2 < spacing * spacing {
                                too_close = true;
                            }
                        }
                    }
                }
            }
            if too_close {
                continue;
            }
            grid.entry(cell).or_default().push([wx, wz]);
        }
        let t = hash01(region.seed, idx, 3);
        let scale =
            region.scale_range[0] + t * (region.scale_range[1] - region.scale_range[0]).max(0.0);
        out.push(GrassInstance {
            position: [wx, height, wz],
            normal: hf.normal_at_world(wx, wz),
            scale,
            rotation_y: hash01(region.seed, idx, 4) * std::f32::consts::TAU,
            variant: (hash01(region.seed, idx, 5) * 4.0) as u8 % 4,
        });
    }
    Ok(out)
}
