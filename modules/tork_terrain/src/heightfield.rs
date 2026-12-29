//! Heightfield storage and sampling: the single source of truth
//! every other terrain system (brush, chunk mesh, grass) reads.

use crate::TerrainError;

/// A regular grid of heights. Sample `(x, z)` sits at world
/// `origin + (x * cell_size, z * cell_size)` on the ground plane.
#[derive(Clone, Debug)]
pub struct Heightfield {
    width: usize,
    depth: usize,
    cell_size: f32,
    origin: [f32; 2],
    heights: Vec<f32>,
}

impl Heightfield {
    pub fn new(
        width: usize,
        depth: usize,
        cell_size: f32,
        origin: [f32; 2],
    ) -> Result<Self, TerrainError> {
        if width < 2 || depth < 2 {
            return Err(TerrainError::BadDimensions { width, depth });
        }
        if !cell_size.is_finite() || cell_size <= 0.0 {
            return Err(TerrainError::BadCellSize(cell_size));
        }
        if !origin.iter().all(|v| v.is_finite()) {
            return Err(TerrainError::NonFinite("origin"));
        }
        Ok(Self {
            width,
            depth,
            cell_size,
            origin,
            heights: vec![0.0; width * depth],
        })
    }

    pub fn from_heights(
        width: usize,
        depth: usize,
        cell_size: f32,
        origin: [f32; 2],
        heights: Vec<f32>,
    ) -> Result<Self, TerrainError> {
        let mut hf = Self::new(width, depth, cell_size, origin)?;
        if heights.len() != width * depth {
            return Err(TerrainError::HeightCount {
                expected: width * depth,
                got: heights.len(),
            });
        }
        if !heights.iter().all(|h| h.is_finite()) {
            return Err(TerrainError::NonFinite("heights"));
        }
        hf.heights = heights;
        Ok(hf)
    }

    pub fn width(&self) -> usize {
        self.width
    }
    pub fn depth(&self) -> usize {
        self.depth
    }
    pub fn cell_size(&self) -> f32 {
        self.cell_size
    }
    pub fn origin(&self) -> [f32; 2] {
        self.origin
    }
    pub fn heights(&self) -> &[f32] {
        &self.heights
    }
    pub fn heights_mut(&mut self) -> &mut [f32] {
        &mut self.heights
    }

    #[inline]
    pub fn index(&self, x: usize, z: usize) -> usize {
        z * self.width + x
    }

    pub fn height_at(&self, x: usize, z: usize) -> f32 {
        self.heights[self.index(x.min(self.width - 1), z.min(self.depth - 1))]
    }

    pub fn set_height(&mut self, x: usize, z: usize, h: f32) {
        if x < self.width && z < self.depth && h.is_finite() {
            let i = self.index(x, z);
            self.heights[i] = h;
        }
    }

    /// World ground-plane position of a grid sample.
    pub fn sample_world(&self, x: usize, z: usize) -> [f32; 2] {
        [
            self.origin[0] + x as f32 * self.cell_size,
            self.origin[1] + z as f32 * self.cell_size,
        ]
    }

    /// Grid-space coordinates of a world point (fractional).
    pub fn world_to_grid(&self, wx: f32, wz: f32) -> [f32; 2] {
        [
            (wx - self.origin[0]) / self.cell_size,
            (wz - self.origin[1]) / self.cell_size,
        ]
    }

    pub fn contains_world(&self, wx: f32, wz: f32) -> bool {
        let [gx, gz] = self.world_to_grid(wx, wz);
        gx >= 0.0 && gz >= 0.0 && gx <= (self.width - 1) as f32 && gz <= (self.depth - 1) as f32
    }

    /// Bilinear height at a world point, clamped to the border.
    pub fn sample_height(&self, wx: f32, wz: f32) -> f32 {
        let [gx, gz] = self.world_to_grid(wx, wz);
        self.sample_grid(gx, gz)
    }

    pub fn sample_grid(&self, gx: f32, gz: f32) -> f32 {
        let gx = gx.clamp(0.0, (self.width - 1) as f32);
        let gz = gz.clamp(0.0, (self.depth - 1) as f32);
        let x0 = gx.floor() as usize;
        let z0 = gz.floor() as usize;
        let x1 = (x0 + 1).min(self.width - 1);
        let z1 = (z0 + 1).min(self.depth - 1);
        let tx = gx - x0 as f32;
        let tz = gz - z0 as f32;
        let h00 = self.height_at(x0, z0);
        let h10 = self.height_at(x1, z0);
        let h01 = self.height_at(x0, z1);
        let h11 = self.height_at(x1, z1);
        (h00 * (1.0 - tx) + h10 * tx) * (1.0 - tz) + (h01 * (1.0 - tx) + h11 * tx) * tz
    }

    /// Surface normal at a grid sample, central differences over
    /// the full-resolution field (so chunk LOD borders agree).
    pub fn normal_at(&self, x: usize, z: usize) -> [f32; 3] {
        let xl = x.saturating_sub(1);
        let xr = (x + 1).min(self.width - 1);
        let zd = z.saturating_sub(1);
        let zu = (z + 1).min(self.depth - 1);
        let dx =
            (self.height_at(xr, z) - self.height_at(xl, z)) / ((xr - xl) as f32 * self.cell_size);
        let dz =
            (self.height_at(x, zu) - self.height_at(x, zd)) / ((zu - zd) as f32 * self.cell_size);
        normalize3([-dx, 1.0, -dz])
    }

    pub fn normal_at_world(&self, wx: f32, wz: f32) -> [f32; 3] {
        let e = self.cell_size;
        let dx = (self.sample_height(wx + e, wz) - self.sample_height(wx - e, wz)) / (2.0 * e);
        let dz = (self.sample_height(wx, wz + e) - self.sample_height(wx, wz - e)) / (2.0 * e);
        normalize3([-dx, 1.0, -dz])
    }

    /// Slope angle in radians (0 = flat) at a world point.
    pub fn slope_at_world(&self, wx: f32, wz: f32) -> f32 {
        let n = self.normal_at_world(wx, wz);
        n[1].clamp(-1.0, 1.0).acos()
    }
}

pub(crate) fn normalize3(v: [f32; 3]) -> [f32; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len <= f32::EPSILON || !len.is_finite() {
        return [0.0, 1.0, 0.0];
    }
    [v[0] / len, v[1] / len, v[2] / len]
}
