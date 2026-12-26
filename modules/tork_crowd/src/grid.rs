//! Uniform spatial grid for neighbour search.
//!
//! Implemented as a dense counting-sort grid over the agents'
//! bounding box (no hash map in the hot path): build is O(n + cells),
//! and a query scans only the cells the search circle actually
//! touches, row by row. Results are sorted by (distance, agent id) —
//! the sort is what makes neighbour order (and therefore the whole
//! step) deterministic regardless of storage order.
//!
//! Cell size is chosen near the typical agent diameter, but capped so
//! the grid never exceeds 256x256 cells however far apart agents are
//! spread (a sparse world gets bigger cells, not a huge allocation).

use crate::agent::Agent;
use crate::vec2::Vec2;

pub struct SpatialGrid {
    origin: Vec2,
    cell_size: f32,
    cols: usize,
    rows: usize,
    /// Start index into `ids` for each cell, plus a sentinel at the end.
    cell_starts: Vec<usize>,
    /// Agent ids sorted by cell.
    ids: Vec<usize>,
}

impl SpatialGrid {
    /// `desired_cell_size` is a hint (about one agent diameter works
    /// well); the actual size may grow to respect the cell cap.
    pub fn build(agents: &[Agent], desired_cell_size: f32) -> Self {
        if agents.is_empty() {
            return SpatialGrid {
                origin: Vec2::ZERO,
                cell_size: 1.0,
                cols: 0,
                rows: 0,
                cell_starts: vec![0],
                ids: Vec::new(),
            };
        }
        let mut min = agents[0].pos;
        let mut max = agents[0].pos;
        for a in agents {
            min.x = min.x.min(a.pos.x);
            min.y = min.y.min(a.pos.y);
            max.x = max.x.max(a.pos.x);
            max.y = max.y.max(a.pos.y);
        }
        let extent = Vec2::new((max.x - min.x).max(0.01), (max.y - min.y).max(0.01));
        let cell_size = desired_cell_size
            .max(0.05)
            .max(extent.x / 256.0)
            .max(extent.y / 256.0);
        let cols = ((extent.x / cell_size).ceil() as usize).max(1);
        let rows = ((extent.y / cell_size).ceil() as usize).max(1);

        let cell_index = |pos: Vec2| -> usize {
            let cx = (((pos.x - min.x) / cell_size) as usize).min(cols - 1);
            let cy = (((pos.y - min.y) / cell_size) as usize).min(rows - 1);
            cy * cols + cx
        };

        // Counting sort agents into cells.
        let mut cell_starts = vec![0usize; cols * rows + 1];
        for a in agents {
            cell_starts[cell_index(a.pos) + 1] += 1;
        }
        for i in 0..cols * rows {
            cell_starts[i + 1] += cell_starts[i];
        }
        let mut ids = vec![0usize; agents.len()];
        let mut cursor = cell_starts[..cols * rows].to_vec();
        for (id, a) in agents.iter().enumerate() {
            let cell = cell_index(a.pos);
            ids[cursor[cell]] = id;
            cursor[cell] += 1;
        }

        SpatialGrid {
            origin: min,
            cell_size,
            cols,
            rows,
            cell_starts,
            ids,
        }
    }

    /// Ids of agents within `radius` of `pos` (excluding `self_id`),
    /// nearest first, ties broken by id, capped at `max_count`.
    pub fn neighbours(
        &self,
        agents: &[Agent],
        self_id: usize,
        pos: Vec2,
        radius: f32,
        max_count: usize,
    ) -> Vec<usize> {
        let mut candidates = Vec::new();
        let mut out = Vec::new();
        self.neighbours_into(agents, self_id, pos, radius, max_count, &mut candidates, &mut out);
        out
    }

    /// Buffer-reusing form of [`SpatialGrid::neighbours`] for the hot
    /// path: `candidates` and `out` are cleared and refilled, so a
    /// steady-state step allocates nothing per agent.
    #[allow(clippy::too_many_arguments)]
    pub fn neighbours_into(
        &self,
        agents: &[Agent],
        self_id: usize,
        pos: Vec2,
        radius: f32,
        max_count: usize,
        candidates: &mut Vec<(f32, usize)>,
        out: &mut Vec<usize>,
    ) {
        candidates.clear();
        out.clear();
        if self.cols == 0 || max_count == 0 {
            return;
        }
        let r_sq = radius * radius;
        let row_lo = self.row_of(pos.y - radius);
        let row_hi = self.row_of(pos.y + radius);
        let found = candidates;
        for row in row_lo..=row_hi {
            // Trim this row's column range to the search circle.
            let cell_y0 = self.origin.y + row as f32 * self.cell_size;
            let nearest_y = pos.y.clamp(cell_y0, cell_y0 + self.cell_size);
            let dy = nearest_y - pos.y;
            if dy * dy > r_sq {
                continue;
            }
            let dx = (r_sq - dy * dy).sqrt();
            let col_lo = self.col_of(pos.x - dx);
            let col_hi = self.col_of(pos.x + dx);
            for col in col_lo..=col_hi {
                let cell = row * self.cols + col;
                for &id in &self.ids[self.cell_starts[cell]..self.cell_starts[cell + 1]] {
                    if id == self_id {
                        continue;
                    }
                    let d_sq = (agents[id].pos - pos).length_sq();
                    if d_sq <= r_sq {
                        found.push((d_sq, id));
                    }
                }
            }
        }
        // Nearest `max_count` without sorting every candidate: partial
        // selection first, then sort only the survivors. The ordering
        // key (distance, id) is total, so the result is deterministic.
        let by_key = |a: &(f32, usize), b: &(f32, usize)| {
            a.0.partial_cmp(&b.0)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.1.cmp(&b.1))
        };
        if found.len() > max_count {
            found.select_nth_unstable_by(max_count - 1, by_key);
            found.truncate(max_count);
        }
        found.sort_by(by_key);
        out.extend(found.iter().map(|&(_, id)| id));
    }

    fn col_of(&self, x: f32) -> usize {
        let c = ((x - self.origin.x) / self.cell_size).floor() as i64;
        c.clamp(0, self.cols as i64 - 1) as usize
    }
    fn row_of(&self, y: f32) -> usize {
        let r = ((y - self.origin.y) / self.cell_size).floor() as i64;
        r.clamp(0, self.rows as i64 - 1) as usize
    }
}
