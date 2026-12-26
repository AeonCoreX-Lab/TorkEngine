//! Terrain height sampling: trait + flat + bilinear heightmap.
//! Callers can implement the trait over Jolt raycasts instead.

pub trait TerrainHeight {
    fn height_at(&self, x: f32, z: f32) -> f32;
}

#[derive(Clone, Copy, Debug)]
pub struct FlatTerrain {
    pub height: f32,
}

impl TerrainHeight for FlatTerrain {
    fn height_at(&self, _x: f32, _z: f32) -> f32 {
        self.height
    }
}

/// Closure adapter (tests, analytic terrain).
impl<F: Fn(f32, f32) -> f32> TerrainHeight for F {
    fn height_at(&self, x: f32, z: f32) -> f32 {
        self(x, z)
    }
}

/// Regular-grid heightmap with bilinear interpolation.
/// Grid covers [origin, origin + (cols-1)*cell] x likewise rows.
#[derive(Clone, Debug)]
pub struct Heightmap {
    pub origin_x: f32,
    pub origin_z: f32,
    pub cell_m: f32,
    pub cols: usize,
    pub rows: usize,
    pub heights: Vec<f32>,
}

impl Heightmap {
    pub fn new(origin_x: f32, origin_z: f32, cell_m: f32, cols: usize, rows: usize, heights: Vec<f32>) -> Self {
        assert_eq!(heights.len(), cols * rows, "heightmap size mismatch");
        Heightmap {
            origin_x,
            origin_z,
            cell_m,
            cols,
            rows,
            heights,
        }
    }

    fn sample(&self, col: usize, row: usize) -> f32 {
        let col = col.min(self.cols - 1);
        let row = row.min(self.rows - 1);
        self.heights[row * self.cols + col]
    }
}

impl TerrainHeight for Heightmap {
    fn height_at(&self, x: f32, z: f32) -> f32 {
        let fx = ((x - self.origin_x) / self.cell_m).clamp(0.0, (self.cols - 1) as f32);
        let fz = ((z - self.origin_z) / self.cell_m).clamp(0.0, (self.rows - 1) as f32);
        let cx = fx.floor() as usize;
        let cz = fz.floor() as usize;
        let tx = fx - cx as f32;
        let tz = fz - cz as f32;
        let h00 = self.sample(cx, cz);
        let h10 = self.sample(cx + 1, cz);
        let h01 = self.sample(cx, cz + 1);
        let h11 = self.sample(cx + 1, cz + 1);
        let top = h00 + (h10 - h00) * tx;
        let bottom = h01 + (h11 - h01) * tx;
        top + (bottom - top) * tz
    }
}
