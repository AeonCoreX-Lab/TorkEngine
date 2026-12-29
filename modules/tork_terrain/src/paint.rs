//! Paint (splat) layers: per-sample material weights.
//!
//! Invariant: weights at every sample are finite, non-negative
//! and sum to 1. Every mutating operation re-normalises, so the
//! invariant cannot be broken from outside. Painted weights are
//! the mask source for `tork_pcg` scatter and material-parameter
//! globals (the measured gap this module fills next to
//! Terrain3D's own editor tools).

use crate::TerrainError;

pub const MAX_PAINT_LAYERS: usize = 8;

#[derive(Clone, Debug)]
pub struct PaintLayers {
    width: usize,
    depth: usize,
    layers: usize,
    /// Row-major samples, `layers` weights per sample.
    weights: Vec<f32>,
}

impl PaintLayers {
    pub fn new(width: usize, depth: usize, layers: usize) -> Result<Self, TerrainError> {
        if width < 2 || depth < 2 {
            return Err(TerrainError::BadDimensions { width, depth });
        }
        if layers == 0 || layers > MAX_PAINT_LAYERS {
            return Err(TerrainError::BadLayerCount(layers));
        }
        let mut weights = vec![0.0; width * depth * layers];
        for s in 0..width * depth {
            weights[s * layers] = 1.0;
        }
        Ok(Self {
            width,
            depth,
            layers,
            weights,
        })
    }

    pub fn layers(&self) -> usize {
        self.layers
    }
    pub fn width(&self) -> usize {
        self.width
    }
    pub fn depth(&self) -> usize {
        self.depth
    }
    pub fn weights(&self) -> &[f32] {
        &self.weights
    }

    fn sample_offset(&self, x: usize, z: usize) -> usize {
        (z.min(self.depth - 1) * self.width + x.min(self.width - 1)) * self.layers
    }

    pub fn weights_at(&self, x: usize, z: usize) -> &[f32] {
        let o = self.sample_offset(x, z);
        &self.weights[o..o + self.layers]
    }

    pub fn weight_at(&self, x: usize, z: usize, layer: usize) -> f32 {
        if layer >= self.layers {
            return 0.0;
        }
        self.weights_at(x, z)[layer]
    }

    pub fn dominant_layer(&self, x: usize, z: usize) -> usize {
        let w = self.weights_at(x, z);
        let mut best = 0;
        for (i, &v) in w.iter().enumerate() {
            if v > w[best] {
                best = i;
            }
        }
        best
    }

    /// Bilinear weight of `layer` at fractional grid coordinates.
    pub fn sample_grid(&self, gx: f32, gz: f32, layer: usize) -> f32 {
        if layer >= self.layers {
            return 0.0;
        }
        let gx = gx.clamp(0.0, (self.width - 1) as f32);
        let gz = gz.clamp(0.0, (self.depth - 1) as f32);
        let x0 = gx.floor() as usize;
        let z0 = gz.floor() as usize;
        let x1 = (x0 + 1).min(self.width - 1);
        let z1 = (z0 + 1).min(self.depth - 1);
        let tx = gx - x0 as f32;
        let tz = gz - z0 as f32;
        let v = |x: usize, z: usize| self.weight_at(x, z, layer);
        (v(x0, z0) * (1.0 - tx) + v(x1, z0) * tx) * (1.0 - tz)
            + (v(x0, z1) * (1.0 - tx) + v(x1, z1) * tx) * tz
    }

    /// Set one sample's full weight vector (command undo path).
    /// Re-normalises; an all-zero/non-finite vector falls back to
    /// layer 0 so the invariant holds.
    pub fn set_weights(&mut self, x: usize, z: usize, values: &[f32]) {
        if x >= self.width || z >= self.depth {
            return;
        }
        let o = (z * self.width + x) * self.layers;
        let mut sum = 0.0f32;
        for i in 0..self.layers {
            let v = values.get(i).copied().unwrap_or(0.0);
            let v = if v.is_finite() { v.max(0.0) } else { 0.0 };
            self.weights[o + i] = v;
            sum += v;
        }
        if sum <= f32::EPSILON {
            for i in 0..self.layers {
                self.weights[o + i] = if i == 0 { 1.0 } else { 0.0 };
            }
        } else {
            for i in 0..self.layers {
                self.weights[o + i] /= sum;
            }
        }
    }

    /// Blend `layer` toward full coverage by `amount` (0..=1) at
    /// one sample: the brush paint primitive. Other layers scale
    /// down proportionally, keeping their relative mix.
    pub fn blend_toward(&mut self, x: usize, z: usize, layer: usize, amount: f32) {
        if layer >= self.layers || x >= self.width || z >= self.depth {
            return;
        }
        let amount = amount.clamp(0.0, 1.0);
        if amount <= 0.0 {
            return;
        }
        let mut next: Vec<f32> = self.weights_at(x, z).to_vec();
        for (i, v) in next.iter_mut().enumerate() {
            let target = if i == layer { 1.0 } else { 0.0 };
            *v += (target - *v) * amount;
        }
        self.set_weights(x, z, &next);
    }
}
