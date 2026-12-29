//! Brush shape/falloff and the sculpt/paint operations.
//!
//! A brush dab is a pure function of (terrain, centre, params):
//! it mutates the terrain and returns the sparse delta patch it
//! caused, which is exactly what the command layer stores for
//! undo. Dabs never touch samples outside their radius.

use crate::{Terrain, TerrainError};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Falloff {
    /// Full strength inside, hard edge.
    Constant,
    Linear,
    /// Smoothstep edge — the editor default.
    Smooth,
}

impl Falloff {
    /// Weight at normalised radius `t` (0 centre, 1 edge).
    pub fn weight(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Falloff::Constant => 1.0,
            Falloff::Linear => 1.0 - t,
            Falloff::Smooth => {
                let s = 1.0 - t;
                s * s * (3.0 - 2.0 * s)
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Brush {
    /// World-space centre on the ground plane.
    pub center: [f32; 2],
    /// Radius in world units (> 0).
    pub radius: f32,
    /// Strength 0..=1 for paint/flatten/smooth; metres per dab at
    /// full falloff for raise/lower (scaled by `strength`).
    pub strength: f32,
    pub falloff: Falloff,
}

impl Brush {
    pub fn new(center: [f32; 2], radius: f32, strength: f32) -> Result<Self, TerrainError> {
        let b = Brush {
            center,
            radius,
            strength,
            falloff: Falloff::Smooth,
        };
        b.validate()?;
        Ok(b)
    }

    pub fn validate(&self) -> Result<(), TerrainError> {
        if !self.center.iter().all(|v| v.is_finite()) {
            return Err(TerrainError::NonFinite("brush center"));
        }
        if !self.radius.is_finite() || self.radius <= 0.0 {
            return Err(TerrainError::BadBrushRadius(self.radius));
        }
        if !self.strength.is_finite() || self.strength < 0.0 {
            return Err(TerrainError::BadBrushStrength(self.strength));
        }
        Ok(())
    }

    /// Grid samples whose centres fall inside the brush, with
    /// their falloff weights. Deterministic scan order.
    fn affected(&self, terrain: &Terrain) -> Vec<(usize, usize, f32)> {
        let hf = &terrain.heightfield;
        let [cgx, cgz] = hf.world_to_grid(self.center[0], self.center[1]);
        let r_cells = self.radius / hf.cell_size();
        let x_lo = ((cgx - r_cells).floor() as i64).max(0) as usize;
        let z_lo = ((cgz - r_cells).floor() as i64).max(0) as usize;
        let x_hi = ((cgx + r_cells).ceil() as i64).min(hf.width() as i64 - 1);
        let z_hi = ((cgz + r_cells).ceil() as i64).min(hf.depth() as i64 - 1);
        let mut out = Vec::new();
        if x_hi < 0 || z_hi < 0 {
            return out;
        }
        for z in z_lo..=(z_hi as usize) {
            for x in x_lo..=(x_hi as usize) {
                let w = hf.sample_world(x, z);
                let d = ((w[0] - self.center[0]).powi(2) + (w[1] - self.center[1]).powi(2)).sqrt();
                if d <= self.radius {
                    let weight = self.falloff.weight(d / self.radius);
                    if weight > 0.0 {
                        out.push((x, z, weight));
                    }
                }
            }
        }
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SculptMode {
    Raise,
    Lower,
    /// Blend toward the mean height under the brush.
    Smooth,
    /// Blend toward a fixed target height (plateaus, roads).
    Flatten {
        target: f32,
    },
}

/// One changed height sample: grid index plus before/after.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeightDelta {
    pub index: usize,
    pub before: f32,
    pub after: f32,
}

/// One changed paint sample: grid coords plus before/after
/// weight vectors (padded to the layer count at apply time).
#[derive(Clone, Debug, PartialEq)]
pub struct PaintDelta {
    pub x: usize,
    pub z: usize,
    pub before: Vec<f32>,
    pub after: Vec<f32>,
}

/// Apply one sculpt dab. Returns only samples that changed.
pub fn sculpt(
    terrain: &mut Terrain,
    brush: &Brush,
    mode: SculptMode,
) -> Result<Vec<HeightDelta>, TerrainError> {
    brush.validate()?;
    if let SculptMode::Flatten { target } = mode {
        if !target.is_finite() {
            return Err(TerrainError::NonFinite("flatten target"));
        }
    }
    let affected = brush.affected(terrain);
    // Smooth reads the pre-dab field only (no scan-order bias).
    let mean = if mode == SculptMode::Smooth && !affected.is_empty() {
        let sum: f32 = affected
            .iter()
            .map(|&(x, z, _)| terrain.heightfield.height_at(x, z))
            .sum();
        sum / affected.len() as f32
    } else {
        0.0
    };
    let mut deltas = Vec::new();
    for (x, z, w) in affected {
        let before = terrain.heightfield.height_at(x, z);
        let amount = brush.strength * w;
        let after = match mode {
            SculptMode::Raise => before + amount,
            SculptMode::Lower => before - amount,
            SculptMode::Smooth => before + (mean - before) * amount.clamp(0.0, 1.0),
            SculptMode::Flatten { target } => before + (target - before) * amount.clamp(0.0, 1.0),
        };
        if after.is_finite() && (after - before).abs() > f32::EPSILON {
            terrain.heightfield.set_height(x, z, after);
            deltas.push(HeightDelta {
                index: terrain.heightfield.index(x, z),
                before,
                after,
            });
        }
    }
    Ok(deltas)
}

/// Apply one paint dab toward `layer`. Returns changed samples.
pub fn paint(
    terrain: &mut Terrain,
    brush: &Brush,
    layer: usize,
) -> Result<Vec<PaintDelta>, TerrainError> {
    brush.validate()?;
    if layer >= terrain.paint.layers() {
        return Err(TerrainError::BadLayer(layer));
    }
    let affected = brush.affected(terrain);
    let mut deltas = Vec::new();
    for (x, z, w) in affected {
        let before: Vec<f32> = terrain.paint.weights_at(x, z).to_vec();
        terrain
            .paint
            .blend_toward(x, z, layer, (brush.strength * w).clamp(0.0, 1.0));
        let after: Vec<f32> = terrain.paint.weights_at(x, z).to_vec();
        if before
            .iter()
            .zip(&after)
            .any(|(a, b)| (a - b).abs() > f32::EPSILON)
        {
            deltas.push(PaintDelta {
                x,
                z,
                before,
                after,
            });
        }
    }
    Ok(deltas)
}
