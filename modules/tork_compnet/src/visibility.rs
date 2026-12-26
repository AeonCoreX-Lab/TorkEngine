//! Server-side anti-wallhack visibility culling.
//!
//! A wallhack can only render what the client receives. So the server
//! must not *send* hidden players' state at all: for each client, this
//! module decides which other players are potentially visible and the
//! caller replicates only those. Two filters compose:
//!
//! 1. **PVS grid** (potentially visible set): the map's ground plane is
//!    divided into cells; a precomputed cell-to-cell visibility table
//!    rejects whole regions cheaply (the classic Quake-style PVS idea,
//!    reimplemented here as a plain grid).
//! 2. **Line-of-sight**: surviving candidates are segment-tested
//!    against wall boxes from the observer's eye to the target, so a
//!    player behind a wall inside a "visible" cell is still culled.
//!
//! Honest limits: this is a culling *decision* layer, not a guarantee.
//! Sound cues, shadows, abilities and other game systems can still leak
//! information if the game replicates them unculled. The PVS table here
//! can be computed from wall boxes by sampling cell centres
//! ([`PvsGrid::compute_from_walls`]) — good enough for prototyping and
//! small maps; a production level compiler would bake a finer PVS
//! offline. Culling is also deliberately conservative near cell edges:
//! when in doubt it sends, because a popping-in enemy is a gameplay bug
//! while one extra replicated player is only a smaller security margin.

use crate::geom::{Shape, Vec3};

/// An occluding wall volume (axis-aligned box).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wall {
    pub min: Vec3,
    pub max: Vec3,
}

impl Wall {
    pub fn new(min: Vec3, max: Vec3) -> Self {
        Wall { min, max }
    }

    fn shape(&self) -> Shape {
        Shape::Aabb {
            min: self.min,
            max: self.max,
        }
    }

    /// Does this wall block the segment `from..to`?
    pub fn blocks(&self, from: Vec3, to: Vec3) -> bool {
        self.shape().segment_intersects(from, to)
    }
}

/// Clear line of sight between two points against all walls.
pub fn line_of_sight_clear(from: Vec3, to: Vec3, walls: &[Wall]) -> bool {
    !walls.iter().any(|w| w.blocks(from, to))
}

/// Potentially-visible-set grid over the XZ ground plane.
#[derive(Clone, Debug)]
pub struct PvsGrid {
    origin: Vec3,
    cell_size: f32,
    width: usize, // cells along X
    depth: usize, // cells along Z
    /// Row-major `visible[from_cell * cell_count + to_cell]`.
    visible: Vec<bool>,
}

impl PvsGrid {
    /// A grid where every cell sees every other cell (PVS filter
    /// disabled; line-of-sight still applies). Useful as a starting
    /// point before a map's PVS is baked.
    pub fn new_all_visible(origin: Vec3, cell_size: f32, width: usize, depth: usize) -> Self {
        let cells = width * depth;
        PvsGrid {
            origin,
            cell_size: cell_size.max(0.01),
            width,
            depth,
            visible: vec![true; cells * cells],
        }
    }

    pub fn cell_count(&self) -> usize {
        self.width * self.depth
    }

    /// Cell index containing `pos`, or `None` outside the grid.
    /// Height (Y) is ignored — the grid is a ground-plane partition.
    pub fn cell_of(&self, pos: Vec3) -> Option<usize> {
        let cx = ((pos.x - self.origin.x) / self.cell_size).floor() as i64;
        let cz = ((pos.z - self.origin.z) / self.cell_size).floor() as i64;
        if cx < 0 || cz < 0 || cx as usize >= self.width || cz as usize >= self.depth {
            return None;
        }
        Some(cz as usize * self.width + cx as usize)
    }

    fn cell_center(&self, cell: usize, eye_height: f32) -> Vec3 {
        let cx = cell % self.width;
        let cz = cell / self.width;
        Vec3::new(
            self.origin.x + (cx as f32 + 0.5) * self.cell_size,
            eye_height,
            self.origin.z + (cz as f32 + 0.5) * self.cell_size,
        )
    }

    /// Mark two cells mutually visible / not visible.
    pub fn set_visible(&mut self, a: usize, b: usize, visible: bool) {
        let n = self.cell_count();
        if a < n && b < n {
            self.visible[a * n + b] = visible;
            self.visible[b * n + a] = visible;
        }
    }

    /// Bake the PVS table from wall boxes: cell A sees cell B if the
    /// segment between their centres at `eye_height` is unoccluded.
    /// O(cells^2 * walls) — a level-load/offline step, not per-tick.
    /// Sampling only centres can over-cull around corners; pair with
    /// generous cell sizes or hand-tune with [`PvsGrid::set_visible`].
    pub fn compute_from_walls(&mut self, walls: &[Wall], eye_height: f32) {
        let n = self.cell_count();
        for a in 0..n {
            for b in a..n {
                let clear = a == b
                    || line_of_sight_clear(
                        self.cell_center(a, eye_height),
                        self.cell_center(b, eye_height),
                        walls,
                    );
                self.visible[a * n + b] = clear;
                self.visible[b * n + a] = clear;
            }
        }
    }

    /// Could a player at `from` potentially see a player at `to`,
    /// according to the PVS table alone? Positions outside the grid
    /// are treated as visible (conservative: never cull what the grid
    /// does not cover).
    pub fn potentially_visible(&self, from: Vec3, to: Vec3) -> bool {
        match (self.cell_of(from), self.cell_of(to)) {
            (Some(a), Some(b)) => self.visible[a * self.cell_count() + b],
            _ => true,
        }
    }
}

/// One player's replication-relevant state for culling.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CullCandidate {
    pub player: u64,
    /// Eye position (for observers) / body centre (for targets); the
    /// caller picks consistent points, typically eye-to-chest.
    pub position: Vec3,
}

/// Decide which players' state may be sent to `observer`.
///
/// A candidate is sent only if it is within `max_range`, in a
/// PVS-visible cell, *and* has clear line of sight. The observer
/// themself is never included. Everyone not returned must receive
/// **no** state in this client's snapshot — that absence is the
/// anti-wallhack property.
///
/// `always_send` lists players exempt from culling (e.g. teammates,
/// whom most tactical shooters always replicate). Exempting a player
/// is a deliberate design decision: their position *will* be visible
/// to a wallhack, so only exempt players the design already reveals.
pub fn cull_for_client(
    observer: u64,
    observer_eye: Vec3,
    candidates: &[CullCandidate],
    pvs: &PvsGrid,
    walls: &[Wall],
    max_range: f32,
    always_send: &[u64],
) -> Vec<u64> {
    candidates
        .iter()
        .filter(|c| c.player != observer)
        .filter(|c| {
            if always_send.contains(&c.player) {
                return true;
            }
            if observer_eye.distance_to(c.position) > max_range {
                return false;
            }
            if !pvs.potentially_visible(observer_eye, c.position) {
                return false;
            }
            line_of_sight_clear(observer_eye, c.position, walls)
        })
        .map(|c| c.player)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wall_between() -> Vec<Wall> {
        // Solid wall across x=5, spanning the play area.
        vec![Wall::new(
            Vec3::new(4.9, 0.0, -10.0),
            Vec3::new(5.1, 4.0, 10.0),
        )]
    }

    #[test]
    fn los_blocked_by_wall_clear_around_it() {
        let walls = wall_between();
        let eye = Vec3::new(0.0, 1.6, 0.0);
        assert!(!line_of_sight_clear(eye, Vec3::new(10.0, 1.6, 0.0), &walls));
        assert!(line_of_sight_clear(eye, Vec3::new(3.0, 1.6, 0.0), &walls));
        // Around the end of the wall (z beyond its span).
        assert!(line_of_sight_clear(eye, Vec3::new(10.0, 1.6, 30.0), &walls));
        assert!(line_of_sight_clear(eye, Vec3::new(10.0, 1.6, 0.0), &[]));
    }

    #[test]
    fn cull_hides_player_behind_wall_sends_visible_one() {
        let walls = wall_between();
        let pvs = PvsGrid::new_all_visible(Vec3::new(-20.0, 0.0, -20.0), 5.0, 8, 8);
        let candidates = vec![
            CullCandidate { player: 1, position: Vec3::new(0.0, 1.6, 0.0) }, // observer
            CullCandidate { player: 2, position: Vec3::new(10.0, 1.6, 0.0) }, // behind wall
            CullCandidate { player: 3, position: Vec3::new(3.0, 1.6, 2.0) }, // visible
            CullCandidate { player: 4, position: Vec3::new(10.0, 1.6, 30.0) }, // around wall
        ];
        let sent = cull_for_client(
            1,
            Vec3::new(0.0, 1.6, 0.0),
            &candidates,
            &pvs,
            &walls,
            100.0,
            &[],
        );
        assert_eq!(sent, vec![3, 4]); // 2 hidden: no data sent at all
    }

    #[test]
    fn cull_respects_range_and_always_send_teammates() {
        let pvs = PvsGrid::new_all_visible(Vec3::ZERO, 5.0, 4, 4);
        let candidates = vec![
            CullCandidate { player: 2, position: Vec3::new(50.0, 1.6, 0.0) },
            CullCandidate { player: 3, position: Vec3::new(50.0, 1.6, 5.0) },
        ];
        // Both out of range, but player 3 is a teammate (always sent).
        let sent = cull_for_client(1, Vec3::new(0.0, 1.6, 0.0), &candidates, &pvs, &[], 30.0, &[3]);
        assert_eq!(sent, vec![3]);
    }

    #[test]
    fn pvs_grid_cells_and_baked_visibility() {
        let mut pvs = PvsGrid::new_all_visible(Vec3::new(0.0, 0.0, 0.0), 10.0, 2, 1);
        assert_eq!(pvs.cell_of(Vec3::new(5.0, 0.0, 5.0)), Some(0));
        assert_eq!(pvs.cell_of(Vec3::new(15.0, 0.0, 5.0)), Some(1));
        assert_eq!(pvs.cell_of(Vec3::new(25.0, 0.0, 5.0)), None);
        assert_eq!(pvs.cell_of(Vec3::new(-1.0, 0.0, 5.0)), None);

        // Wall on the cell boundary x=10 blocks centre-to-centre LOS.
        let walls = vec![Wall::new(Vec3::new(9.9, 0.0, 0.0), Vec3::new(10.1, 4.0, 10.0))];
        pvs.compute_from_walls(&walls, 1.6);
        assert!(pvs.potentially_visible(Vec3::new(5.0, 1.6, 5.0), Vec3::new(6.0, 1.6, 5.0)));
        assert!(!pvs.potentially_visible(Vec3::new(5.0, 1.6, 5.0), Vec3::new(15.0, 1.6, 5.0)));
        // Outside the grid: conservative visible.
        assert!(pvs.potentially_visible(Vec3::new(5.0, 1.6, 5.0), Vec3::new(500.0, 1.6, 5.0)));

        // Manual override is symmetric.
        pvs.set_visible(0, 1, true);
        assert!(pvs.potentially_visible(Vec3::new(15.0, 1.6, 5.0), Vec3::new(5.0, 1.6, 5.0)));
    }

    #[test]
    fn pvs_filter_alone_culls_even_with_clear_los() {
        // PVS says not visible (e.g. baked for a door that is shut);
        // the candidate is culled even though no wall blocks the ray.
        let mut pvs = PvsGrid::new_all_visible(Vec3::ZERO, 10.0, 2, 1);
        pvs.set_visible(0, 1, false);
        let candidates = vec![CullCandidate {
            player: 2,
            position: Vec3::new(15.0, 1.6, 5.0),
        }];
        let sent = cull_for_client(1, Vec3::new(5.0, 1.6, 5.0), &candidates, &pvs, &[], 100.0, &[]);
        assert!(sent.is_empty());
    }
}
