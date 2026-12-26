//! Predictive streaming: velocity-lookahead cell priority.

/// One streaming cell on the ground-plane grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CellCoord {
    pub x: i32,
    pub z: i32,
}

impl CellCoord {
    /// Cell centre in world metres for a given cell size.
    pub fn center(&self, cell_size_m: f32) -> [f32; 2] {
        [
            self.x as f32 * cell_size_m + cell_size_m * 0.5,
            self.z as f32 * cell_size_m + cell_size_m * 0.5,
        ]
    }
}

#[derive(Clone, Copy, Debug)]
pub struct StreamingPredictor {
    pub cell_size_m: f32,
    /// Seconds of velocity lookahead for prioritisation.
    pub lookahead_s: f32,
    /// Load cells whose centre is within this of the predicted
    /// position, metres.
    pub load_radius_m: f32,
    /// Unload only beyond this (must exceed load radius for
    /// hysteresis), metres.
    pub unload_radius_m: f32,
}

impl Default for StreamingPredictor {
    fn default() -> Self {
        StreamingPredictor {
            cell_size_m: 128.0,
            lookahead_s: 3.0,
            load_radius_m: 512.0,
            unload_radius_m: 640.0,
        }
    }
}

impl StreamingPredictor {
    /// Where the player will be after the lookahead time at the
    /// current velocity.
    pub fn predicted_pos(&self, pos: [f32; 2], vel: [f32; 2]) -> [f32; 2] {
        [
            pos[0] + vel[0] * self.lookahead_s,
            pos[1] + vel[1] * self.lookahead_s,
        ]
    }

    fn dist_to_predicted(&self, cell: CellCoord, pos: [f32; 2], vel: [f32; 2]) -> f32 {
        let p = self.predicted_pos(pos, vel);
        let c = cell.center(self.cell_size_m);
        ((c[0] - p[0]).powi(2) + (c[1] - p[1]).powi(2)).sqrt()
    }

    /// Priority score for a cell: higher loads sooner. Negative
    /// distance to the predicted position, so cells ahead of a
    /// fast-moving player outrank cells behind at the same current
    /// distance.
    pub fn priority(&self, cell: CellCoord, pos: [f32; 2], vel: [f32; 2]) -> f32 {
        -self.dist_to_predicted(cell, pos, vel)
    }

    /// Cells sorted by descending priority (load order).
    pub fn rank_cells(
        &self,
        cells: &[CellCoord],
        pos: [f32; 2],
        vel: [f32; 2],
    ) -> Vec<(CellCoord, f32)> {
        let mut ranked: Vec<(CellCoord, f32)> =
            cells.iter().map(|&c| (c, self.priority(c, pos, vel))).collect();
        ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        ranked
    }

    pub fn should_load(&self, cell: CellCoord, pos: [f32; 2], vel: [f32; 2]) -> bool {
        self.dist_to_predicted(cell, pos, vel) <= self.load_radius_m
    }

    pub fn should_unload(&self, cell: CellCoord, pos: [f32; 2], vel: [f32; 2]) -> bool {
        self.dist_to_predicted(cell, pos, vel) > self.unload_radius_m
    }

    /// All cells whose centres lie within `radius_m` of a world
    /// position — the candidate set to rank/filter.
    pub fn cells_in_radius(&self, pos: [f32; 2], radius_m: f32) -> Vec<CellCoord> {
        let size = self.cell_size_m.max(1e-6);
        let min_x = ((pos[0] - radius_m) / size).floor() as i32;
        let max_x = ((pos[0] + radius_m) / size).floor() as i32;
        let min_z = ((pos[1] - radius_m) / size).floor() as i32;
        let max_z = ((pos[1] + radius_m) / size).floor() as i32;
        let mut out = Vec::new();
        for z in min_z..=max_z {
            for x in min_x..=max_x {
                let cell = CellCoord { x, z };
                let c = cell.center(size);
                let d = ((c[0] - pos[0]).powi(2) + (c[1] - pos[1]).powi(2)).sqrt();
                if d <= radius_m {
                    out.push(cell);
                }
            }
        }
        out
    }
}
