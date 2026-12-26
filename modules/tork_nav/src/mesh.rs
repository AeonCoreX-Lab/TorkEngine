//! The tiled navmesh: base geometry + dynamic obstacles, dirty-tile
//! rebuild queue with a per-frame budget, and path queries over the
//! *built* tiles.
//!
//! Workflow (TileCache-style): adding/removing/moving an obstacle
//! only marks the overlapped tiles dirty. Queries keep using the
//! previously built tiles until `update(budget)` rebuilds them —
//! call it once per frame with a tile budget to spread the cost.

use crate::astar;
use crate::obstacle::{ObstacleId, ObstacleShape};
use crate::tile::Tile;
use crate::vec2::Vec2;
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathStatus {
    /// Reached the goal cell.
    Complete,
    /// Goal unreachable; path ends at the closest cell A* reached.
    Partial,
}

#[derive(Clone, Debug)]
pub struct Path {
    pub status: PathStatus,
    /// World-space waypoints (cell centres; smoothed unless the
    /// query disabled smoothing). Last point is the goal cell centre
    /// for a complete path.
    pub waypoints: Vec<Vec2>,
    /// Full cell route before smoothing, start..=end.
    pub cells: Vec<(usize, usize)>,
    /// A* cost in world units (area-cost weighted).
    pub cost: f32,
    /// Mesh version the path was computed against; compare with
    /// `NavMesh::version` to detect staleness after tile rebuilds.
    pub mesh_version: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct PathOptions {
    /// Greedy line-of-sight string pulling over the cell route.
    pub smooth: bool,
    /// Return a partial path toward an unreachable goal.
    pub allow_partial: bool,
    /// If start/goal land in a blocked cell, snap to the nearest
    /// walkable cell within this many cells (Chebyshev rings).
    pub snap_radius: usize,
}

impl Default for PathOptions {
    fn default() -> Self {
        PathOptions {
            smooth: true,
            allow_partial: false,
            snap_radius: 8,
        }
    }
}

pub struct NavMesh {
    width: usize,
    height: usize,
    cell_size: f32,
    origin: Vec2,
    tile_size: usize,
    tiles_x: usize,
    tiles: Vec<Tile>,
    /// Static geometry layer (walls baked from the level).
    base_blocked: Vec<bool>,
    /// Per-cell traversal cost multiplier (>= 0.1).
    area_cost: Vec<f32>,
    min_area_cost: f32,
    obstacles: Vec<Option<ObstacleShape>>,
    next_obstacle: u64,
    dirty_queue: VecDeque<usize>,
    in_dirty_queue: Vec<bool>,
    version: u64,
    total_rebuilds: u64,
}

impl NavMesh {
    /// `width × height` cells of `cell_size` world units, lower-left
    /// corner at `origin`, grouped into `tile_size²`-cell tiles.
    /// All tiles are built once here.
    pub fn new(
        width: usize,
        height: usize,
        cell_size: f32,
        origin: Vec2,
        tile_size: usize,
    ) -> Self {
        assert!(width > 0 && height > 0, "navmesh must be non-empty");
        assert!(cell_size > 0.0, "cell_size must be positive");
        let tile_size = tile_size.max(1);
        let tiles_x = width.div_ceil(tile_size);
        let tiles_y = height.div_ceil(tile_size);
        let tiles = (0..tiles_x * tiles_y)
            .map(|i| {
                let tx = i % tiles_x;
                let ty = i / tiles_x;
                let w = tile_size.min(width - tx * tile_size);
                let h = tile_size.min(height - ty * tile_size);
                Tile::new(w, h)
            })
            .collect::<Vec<_>>();
        let tile_count = tiles.len();
        let mut mesh = NavMesh {
            width,
            height,
            cell_size,
            origin,
            tile_size,
            tiles_x,
            tiles,
            base_blocked: vec![false; width * height],
            area_cost: vec![1.0; width * height],
            min_area_cost: 1.0,
            obstacles: Vec::new(),
            next_obstacle: 0,
            dirty_queue: VecDeque::new(),
            in_dirty_queue: vec![false; tile_count],
            version: 0,
            total_rebuilds: 0,
        };
        for i in 0..tile_count {
            mesh.mark_dirty(i);
        }
        mesh.update(usize::MAX);
        mesh
    }

    pub fn width(&self) -> usize {
        self.width
    }
    pub fn height(&self) -> usize {
        self.height
    }
    pub fn cell_size(&self) -> f32 {
        self.cell_size
    }
    pub fn tile_count(&self) -> usize {
        self.tiles.len()
    }
    /// Bumps whenever tiles rebuild or area costs change.
    pub fn version(&self) -> u64 {
        self.version
    }
    pub fn total_rebuilds(&self) -> u64 {
        self.total_rebuilds
    }
    pub fn pending_tiles(&self) -> usize {
        self.dirty_queue.len()
    }
    pub fn tile_rebuild_count(&self, tile_x: usize, tile_y: usize) -> u64 {
        self.tiles[tile_y * self.tiles_x + tile_x].rebuild_count
    }

    pub fn cell_center(&self, x: usize, y: usize) -> Vec2 {
        Vec2::new(
            self.origin.x + (x as f32 + 0.5) * self.cell_size,
            self.origin.y + (y as f32 + 0.5) * self.cell_size,
        )
    }

    pub fn world_to_cell(&self, p: Vec2) -> Option<(usize, usize)> {
        let fx = ((p.x - self.origin.x) / self.cell_size).floor();
        let fy = ((p.y - self.origin.y) / self.cell_size).floor();
        if fx < 0.0 || fy < 0.0 || fx >= self.width as f32 || fy >= self.height as f32 {
            None
        } else {
            Some((fx as usize, fy as usize))
        }
    }

    /// Walkability from the *built tiles* — stale for tiles still in
    /// the dirty queue, by design (see module docs).
    pub fn is_walkable_cell(&self, x: usize, y: usize) -> bool {
        if x >= self.width || y >= self.height {
            return false;
        }
        let tile = &self.tiles[(y / self.tile_size) * self.tiles_x + (x / self.tile_size)];
        tile.get(x % self.tile_size, y % self.tile_size)
    }

    pub fn is_walkable_world(&self, p: Vec2) -> bool {
        match self.world_to_cell(p) {
            Some((x, y)) => self.is_walkable_cell(x, y),
            None => false,
        }
    }

    pub(crate) fn area_cost(&self, x: usize, y: usize) -> f32 {
        self.area_cost[y * self.width + x]
    }

    pub(crate) fn min_area_cost(&self) -> f32 {
        self.min_area_cost
    }

    /// Set static geometry for a cell rectangle (inclusive ranges,
    /// clamped). Dirties the overlapped tiles; call `update`.
    pub fn set_base_blocked_rect(
        &mut self,
        min: (usize, usize),
        max: (usize, usize),
        blocked: bool,
    ) {
        let x1 = max.0.min(self.width - 1);
        let y1 = max.1.min(self.height - 1);
        for y in min.1..=y1 {
            for x in min.0..=x1 {
                self.base_blocked[y * self.width + x] = blocked;
            }
        }
        self.mark_dirty_cells(min, (x1, y1));
    }

    /// Traversal cost multiplier for a cell rectangle (clamped to
    /// >= 0.1; 1.0 = normal, higher = avoided). Costs are read live
    /// by A*, so no tile rebuild is needed, but the version bumps.
    pub fn set_area_cost_rect(&mut self, min: (usize, usize), max: (usize, usize), cost: f32) {
        let x1 = max.0.min(self.width - 1);
        let y1 = max.1.min(self.height - 1);
        for y in min.1..=y1 {
            for x in min.0..=x1 {
                self.area_cost[y * self.width + x] = cost.max(0.1);
            }
        }
        self.min_area_cost = self
            .area_cost
            .iter()
            .copied()
            .fold(f32::INFINITY, f32::min);
        self.version += 1;
    }

    pub fn add_obstacle(&mut self, shape: ObstacleShape) -> ObstacleId {
        let id = ObstacleId(self.next_obstacle);
        self.next_obstacle += 1;
        if self.obstacles.len() <= id.0 as usize {
            self.obstacles.resize(id.0 as usize + 1, None);
        }
        self.obstacles[id.0 as usize] = Some(shape);
        self.mark_dirty_shape(shape);
        id
    }

    pub fn remove_obstacle(&mut self, id: ObstacleId) -> bool {
        match self.obstacles.get_mut(id.0 as usize).and_then(|o| o.take()) {
            Some(shape) => {
                self.mark_dirty_shape(shape);
                true
            }
            None => false,
        }
    }

    pub fn move_obstacle(&mut self, id: ObstacleId, shape: ObstacleShape) -> bool {
        match self.obstacles.get_mut(id.0 as usize) {
            Some(slot @ Some(_)) => {
                let old = slot.replace(shape).unwrap();
                self.mark_dirty_shape(old);
                self.mark_dirty_shape(shape);
                true
            }
            _ => false,
        }
    }

    pub fn obstacle_count(&self) -> usize {
        self.obstacles.iter().filter(|o| o.is_some()).count()
    }

    /// Rebuild up to `max_tiles` dirty tiles (FIFO). Returns how
    /// many were rebuilt. This is the per-frame budget knob.
    pub fn update(&mut self, max_tiles: usize) -> usize {
        let mut rebuilt = 0;
        while rebuilt < max_tiles {
            let Some(tile_index) = self.dirty_queue.pop_front() else {
                break;
            };
            self.in_dirty_queue[tile_index] = false;
            self.rebuild_tile(tile_index);
            rebuilt += 1;
        }
        if rebuilt > 0 {
            self.version += 1;
            self.total_rebuilds += rebuilt as u64;
        }
        rebuilt
    }

    pub fn update_all(&mut self) -> usize {
        self.update(usize::MAX)
    }

    /// Nearest walkable cell to `p` within `max_radius` cells
    /// (expanding Chebyshev rings, deterministic scan order).
    pub fn nearest_walkable(&self, p: Vec2, max_radius: usize) -> Option<(usize, usize)> {
        let (cx, cy) = self.world_to_cell(p)?;
        if self.is_walkable_cell(cx, cy) {
            return Some((cx, cy));
        }
        for r in 1..=max_radius as i64 {
            let mut best: Option<(i64, usize, usize)> = None;
            for dy in -r..=r {
                for dx in -r..=r {
                    if dx.abs() != r && dy.abs() != r {
                        continue;
                    }
                    let x = cx as i64 + dx;
                    let y = cy as i64 + dy;
                    if x < 0 || y < 0 || x >= self.width as i64 || y >= self.height as i64 {
                        continue;
                    }
                    let (x, y) = (x as usize, y as usize);
                    if self.is_walkable_cell(x, y) {
                        let d = dx * dx + dy * dy;
                        if best.map_or(true, |(bd, _, _)| d < bd) {
                            best = Some((d, x, y));
                        }
                    }
                }
            }
            if let Some((_, x, y)) = best {
                return Some((x, y));
            }
        }
        None
    }

    /// A* path query over the built tiles. Deterministic: identical
    /// mesh state and query always produce the identical path
    /// (fixed neighbour order, `(f, h, cell index)` tie-breaking).
    pub fn find_path(&self, start: Vec2, goal: Vec2, options: PathOptions) -> Option<Path> {
        let start_cell = self.nearest_walkable(start, options.snap_radius)?;
        let goal_cell = self.nearest_walkable(goal, options.snap_radius)?;
        astar::find_path(self, start_cell, goal_cell, options)
    }

    /// Straight-line clearance between two world points over built
    /// tiles (grid DDA; diagonal corner crossings require both side
    /// cells to be walkable, matching A*'s no-corner-cutting rule).
    pub fn line_clear(&self, a: Vec2, b: Vec2) -> bool {
        let (Some(ca), Some(cb)) = (self.world_to_cell(a), self.world_to_cell(b)) else {
            return false;
        };
        astar::line_clear_cells(self, ca, cb)
    }

    // ---- internals -------------------------------------------------

    fn mark_dirty(&mut self, tile_index: usize) {
        if !self.in_dirty_queue[tile_index] {
            self.in_dirty_queue[tile_index] = true;
            self.dirty_queue.push_back(tile_index);
        }
    }

    fn mark_dirty_cells(&mut self, min: (usize, usize), max: (usize, usize)) {
        let tx0 = min.0 / self.tile_size;
        let ty0 = min.1 / self.tile_size;
        let tx1 = max.0 / self.tile_size;
        let ty1 = max.1 / self.tile_size;
        for ty in ty0..=ty1 {
            for tx in tx0..=tx1 {
                let i = ty * self.tiles_x + tx;
                self.mark_dirty(i);
            }
        }
    }

    fn mark_dirty_shape(&mut self, shape: ObstacleShape) {
        let (min, max) = shape.bounds();
        // Clamp the shape's cell footprint to the grid; a shape fully
        // outside dirties nothing.
        let x0 = (((min.x - self.origin.x) / self.cell_size).floor() as i64).max(0);
        let y0 = (((min.y - self.origin.y) / self.cell_size).floor() as i64).max(0);
        let x1 = (((max.x - self.origin.x) / self.cell_size).floor() as i64)
            .min(self.width as i64 - 1);
        let y1 = (((max.y - self.origin.y) / self.cell_size).floor() as i64)
            .min(self.height as i64 - 1);
        if x1 < x0 || y1 < y0 {
            return;
        }
        self.mark_dirty_cells((x0 as usize, y0 as usize), (x1 as usize, y1 as usize));
    }

    fn rebuild_tile(&mut self, tile_index: usize) {
        let tx = tile_index % self.tiles_x;
        let ty = tile_index / self.tiles_x;
        let x0 = tx * self.tile_size;
        let y0 = ty * self.tile_size;
        let (tw, th) = {
            let t = &self.tiles[tile_index];
            (t.width, t.height)
        };
        // Collect shapes overlapping this tile once, not per cell.
        let tile_min = Vec2::new(
            self.origin.x + x0 as f32 * self.cell_size,
            self.origin.y + y0 as f32 * self.cell_size,
        );
        let tile_max = Vec2::new(
            tile_min.x + tw as f32 * self.cell_size,
            tile_min.y + th as f32 * self.cell_size,
        );
        let shapes: Vec<ObstacleShape> = self
            .obstacles
            .iter()
            .flatten()
            .copied()
            .filter(|s| {
                let (min, max) = s.bounds();
                max.x >= tile_min.x && min.x <= tile_max.x && max.y >= tile_min.y && min.y <= tile_max.y
            })
            .collect();
        let mut walkable = vec![true; tw * th];
        for ly in 0..th {
            for lx in 0..tw {
                let (x, y) = (x0 + lx, y0 + ly);
                let blocked = self.base_blocked[y * self.width + x]
                    || shapes
                        .iter()
                        .any(|s| s.contains(self.cell_center(x, y)));
                walkable[ly * tw + lx] = !blocked;
            }
        }
        let tile = &mut self.tiles[tile_index];
        tile.walkable = walkable;
        tile.rebuild_count += 1;
    }
}
