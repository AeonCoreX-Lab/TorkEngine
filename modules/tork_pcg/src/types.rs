//! Values flowing along graph edges: height/mask fields and point sets.

/// One scattered/placed instance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub position: [f32; 3],
    /// Rotation about Y, radians.
    pub yaw: f32,
    pub scale: f32,
    /// Terrain height sampled where the point was created (0 if none).
    pub height: f32,
    /// Terrain slope in degrees where created (0 if none/flat).
    pub slope_deg: f32,
}

impl Point {
    pub fn new(position: [f32; 3]) -> Self {
        Self { position, yaw: 0.0, scale: 1.0, height: position[1], slope_deg: 0.0 }
    }
}

/// Regular height field over the XZ plane, with an optional boolean
/// mask (same dimensions). Row-major: index = z * width + x.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub width: usize,
    pub depth: usize,
    /// World size of one cell.
    pub cell: f32,
    /// World XZ of cell (0, 0)'s centre.
    pub origin: [f32; 2],
    pub heights: Vec<f32>,
    pub mask: Option<Vec<bool>>,
}

impl Field {
    pub fn new(width: usize, depth: usize, cell: f32, origin: [f32; 2]) -> Self {
        Self {
            width,
            depth,
            cell,
            origin,
            heights: vec![0.0; width * depth],
            mask: None,
        }
    }

    /// World-space extent covered by cell centres: (min_xz, max_xz).
    pub fn extent(&self) -> ([f32; 2], [f32; 2]) {
        (
            self.origin,
            [
                self.origin[0] + (self.width.saturating_sub(1)) as f32 * self.cell,
                self.origin[1] + (self.depth.saturating_sub(1)) as f32 * self.cell,
            ],
        )
    }

    fn grid_pos(&self, x: f32, z: f32) -> (f32, f32) {
        (
            ((x - self.origin[0]) / self.cell).clamp(0.0, (self.width - 1) as f32),
            ((z - self.origin[1]) / self.cell).clamp(0.0, (self.depth - 1) as f32),
        )
    }

    /// Bilinear height sample, clamped to the field edge.
    pub fn sample_height(&self, x: f32, z: f32) -> f32 {
        if self.width == 0 || self.depth == 0 { return 0.0; }
        let (gx, gz) = self.grid_pos(x, z);
        let x0 = gx.floor() as usize;
        let z0 = gz.floor() as usize;
        let x1 = (x0 + 1).min(self.width - 1);
        let z1 = (z0 + 1).min(self.depth - 1);
        let (tx, tz) = (gx - x0 as f32, gz - z0 as f32);
        let h = |cx: usize, cz: usize| self.heights[cz * self.width + cx];
        let top = h(x0, z0) + (h(x1, z0) - h(x0, z0)) * tx;
        let bottom = h(x0, z1) + (h(x1, z1) - h(x0, z1)) * tx;
        top + (bottom - top) * tz
    }

    /// Slope in degrees from the height gradient (central differences
    /// of the bilinear sample, one cell apart).
    pub fn sample_slope_deg(&self, x: f32, z: f32) -> f32 {
        let e = self.cell.max(1e-6);
        let dx = (self.sample_height(x + e, z) - self.sample_height(x - e, z)) / (2.0 * e);
        let dz = (self.sample_height(x, z + e) - self.sample_height(x, z - e)) / (2.0 * e);
        (dx * dx + dz * dz).sqrt().atan().to_degrees()
    }

    /// Mask lookup at nearest cell; `true` when there is no mask.
    pub fn sample_mask(&self, x: f32, z: f32) -> bool {
        match &self.mask {
            None => true,
            Some(mask) => {
                if self.width == 0 || self.depth == 0 { return false; }
                let (gx, gz) = self.grid_pos(x, z);
                let cx = (gx.round() as usize).min(self.width - 1);
                let cz = (gz.round() as usize).min(self.depth - 1);
                mask[cz * self.width + cx]
            }
        }
    }

    pub fn masked_fraction(&self) -> f32 {
        match &self.mask {
            None => 1.0,
            Some(mask) if mask.is_empty() => 0.0,
            Some(mask) => mask.iter().filter(|&&m| m).count() as f32 / mask.len() as f32,
        }
    }
}

/// A value produced by a node.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Field(Field),
    Points(Vec<Point>),
}

impl Value {
    pub fn kind_name(&self) -> &'static str {
        match self { Value::Field(_) => "Field", Value::Points(_) => "Points" }
    }
    pub fn as_field(&self) -> Option<&Field> {
        match self { Value::Field(f) => Some(f), _ => None }
    }
    pub fn as_points(&self) -> Option<&[Point]> {
        match self { Value::Points(p) => Some(p), _ => None }
    }
}
