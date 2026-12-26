//! Vault / ledge-grab / wall-run eligibility and state logic.
//!
//! The engine (Jolt by default in TorkEngine, but anything that can
//! raycast) supplies raycast results as plain inputs; this module
//! decides what the character may do with them. No physics queries
//! happen here, which keeps the logic deterministic and testable.

use crate::vec3::{clamp, finite, Vec3};

/// One raycast result, as supplied by the physics layer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RayHit {
    pub point: Vec3,
    pub normal: Vec3,
    pub distance: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParkourConfig {
    /// Obstacle top must be between these heights above the feet
    /// to vault (below = step up, above = climb/ledge instead).
    pub vault_min_height: f32,
    pub vault_max_height: f32,
    /// How far ahead the vault obstacle may be.
    pub vault_reach: f32,
    /// Ledge grab: hand target height window above the feet.
    pub ledge_min_height: f32,
    pub ledge_max_height: f32,
    pub ledge_reach: f32,
    /// Wall-run: minimum horizontal speed, wall distance window,
    /// and how vertical the wall normal must be (|normal.y| cap).
    pub wall_run_min_speed: f32,
    pub wall_run_max_distance: f32,
    pub wall_run_max_normal_y: f32,
    pub vault_duration: f32,
    pub wall_run_max_duration: f32,
}
impl Default for ParkourConfig {
    fn default() -> Self {
        Self {
            vault_min_height: 0.4,
            vault_max_height: 1.2,
            vault_reach: 1.1,
            ledge_min_height: 1.4,
            ledge_max_height: 2.6,
            ledge_reach: 0.9,
            wall_run_min_speed: 4.0,
            wall_run_max_distance: 0.9,
            wall_run_max_normal_y: 0.35,
            vault_duration: 0.45,
            wall_run_max_duration: 2.5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WallSide {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TraversalState {
    Grounded,
    Airborne,
    Vaulting { elapsed: f32, from: Vec3, over: Vec3, to: Vec3 },
    LedgeHang { hand: Vec3 },
    WallRun { side: WallSide, elapsed: f32 },
    Grappling,
}

/// Inputs for one tick, gathered by the caller from physics/input.
#[derive(Debug, Clone, Copy, Default)]
pub struct ParkourInput {
    pub grounded: bool,
    pub velocity: Vec3,
    pub facing: Vec3,
    /// Forward ray at shin height (vault obstacle face), if any.
    pub forward_hit: Option<RayHit>,
    /// Downward ray just past the forward hit: the obstacle top.
    pub top_hit: Option<RayHit>,
    /// Forward ray at hand height + downward ray past it (ledge).
    pub ledge_face_hit: Option<RayHit>,
    pub ledge_top_hit: Option<RayHit>,
    /// Side rays for wall-running.
    pub left_wall_hit: Option<RayHit>,
    pub right_wall_hit: Option<RayHit>,
    pub jump_pressed: bool,
    pub drop_pressed: bool,
}

/// Can the character vault? Returns `(over, to)` landing geometry:
/// the obstacle top point to clear and the landing point beyond it.
pub fn vault_target(
    cfg: &ParkourConfig,
    feet: Vec3,
    facing: Vec3,
    forward_hit: Option<RayHit>,
    top_hit: Option<RayHit>,
) -> Option<(Vec3, Vec3)> {
    let face = forward_hit?;
    let top = top_hit?;
    if finite(face.distance) > cfg.vault_reach || face.distance < 0.0 {
        return None;
    }
    // The face must actually face us, not be a floor/wall behind.
    let fwd = facing.horizontal_dir(Vec3::new(0.0, 0.0, 1.0));
    if face.normal.horizontal_dir(fwd.scale(-1.0)).dot(fwd) > -0.3 {
        return None;
    }
    let height = top.point.y - feet.y;
    if height < cfg.vault_min_height || height > cfg.vault_max_height {
        return None;
    }
    // Top surface must be standable-ish (mostly up).
    if top.normal.normalize_or(Vec3::UP).y < 0.6 {
        return None;
    }
    let over = Vec3::new(top.point.x, top.point.y, top.point.z);
    let to = over.add(fwd.scale(0.7));
    Some((over, Vec3::new(to.x, feet.y, to.z)))
}

/// Can the character grab a ledge? Returns the hand position.
pub fn ledge_grab_point(
    cfg: &ParkourConfig,
    feet: Vec3,
    facing: Vec3,
    face_hit: Option<RayHit>,
    top_hit: Option<RayHit>,
) -> Option<Vec3> {
    let face = face_hit?;
    let top = top_hit?;
    if finite(face.distance) > cfg.ledge_reach || face.distance < 0.0 {
        return None;
    }
    let fwd = facing.horizontal_dir(Vec3::new(0.0, 0.0, 1.0));
    if face.normal.horizontal_dir(fwd.scale(-1.0)).dot(fwd) > -0.3 {
        return None;
    }
    let height = top.point.y - feet.y;
    if height < cfg.ledge_min_height || height > cfg.ledge_max_height {
        return None;
    }
    if top.normal.normalize_or(Vec3::UP).y < 0.5 {
        return None;
    }
    Some(Vec3::new(face.point.x, top.point.y, face.point.z))
}

/// Which side, if any, can be wall-run right now.
pub fn wall_run_side(cfg: &ParkourConfig, input: &ParkourInput) -> Option<WallSide> {
    if input.velocity.horizontal_length() < cfg.wall_run_min_speed {
        return None;
    }
    let usable = |hit: Option<RayHit>| -> bool {
        match hit {
            Some(h) => {
                finite(h.distance) >= 0.0
                    && h.distance <= cfg.wall_run_max_distance
                    && h.normal.normalize_or(Vec3::UP).y.abs() <= cfg.wall_run_max_normal_y
            }
            None => false,
        }
    };
    // Prefer the closer wall when both are present (corridor).
    match (input.left_wall_hit, input.right_wall_hit) {
        (Some(l), Some(r)) if usable(Some(l)) && usable(Some(r)) => {
            Some(if l.distance <= r.distance { WallSide::Left } else { WallSide::Right })
        }
        _ if usable(input.left_wall_hit) => Some(WallSide::Left),
        _ if usable(input.right_wall_hit) => Some(WallSide::Right),
        _ => None,
    }
}

/// The traversal state machine. `update` returns the new state;
/// movement integration itself belongs to the character controller.
#[derive(Debug, Clone, Copy)]
pub struct ParkourMachine {
    pub cfg: ParkourConfig,
    pub state: TraversalState,
}

impl ParkourMachine {
    pub fn new(cfg: ParkourConfig) -> Self {
        Self { cfg, state: TraversalState::Grounded }
    }

    /// Position along the vault arc, `t` in `[0, 1]`: linear XZ,
    /// parabolic Y peaking above the obstacle top.
    pub fn vault_position(from: Vec3, over: Vec3, to: Vec3, t: f32) -> Vec3 {
        let t = clamp(t, 0.0, 1.0);
        let x = from.x + (to.x - from.x) * t;
        let z = from.z + (to.z - from.z) * t;
        let base_y = from.y + (to.y - from.y) * t;
        let peak = (over.y - base_y).max(0.0) + 0.25;
        let y = base_y + peak * 4.0 * t * (1.0 - t);
        Vec3::new(x, y, z)
    }

    pub fn update(&mut self, dt: f32, feet: Vec3, input: &ParkourInput) -> TraversalState {
        let dt = clamp(dt, 0.0, 0.1);
        self.state = match self.state {
            TraversalState::Vaulting { elapsed, from, over, to } => {
                let elapsed = elapsed + dt;
                if elapsed >= self.cfg.vault_duration.max(0.01) {
                    if input.grounded { TraversalState::Grounded } else { TraversalState::Airborne }
                } else {
                    TraversalState::Vaulting { elapsed, from, over, to }
                }
            }
            TraversalState::LedgeHang { hand } => {
                if input.drop_pressed {
                    TraversalState::Airborne
                } else if input.jump_pressed {
                    // Mantle up onto the ledge.
                    TraversalState::Vaulting {
                        elapsed: 0.0,
                        from: feet,
                        over: hand,
                        to: Vec3::new(hand.x, hand.y, hand.z),
                    }
                } else {
                    TraversalState::LedgeHang { hand }
                }
            }
            TraversalState::WallRun { side, elapsed } => {
                let elapsed = elapsed + dt;
                let still = wall_run_side(&self.cfg, input) == Some(side);
                if input.jump_pressed || !still || elapsed >= self.cfg.wall_run_max_duration {
                    TraversalState::Airborne
                } else {
                    TraversalState::WallRun { side, elapsed }
                }
            }
            TraversalState::Grappling => TraversalState::Grappling,
            TraversalState::Grounded | TraversalState::Airborne => {
                // Vault has priority when running into a low obstacle.
                if input.velocity.horizontal_length() > 1.0 {
                    if let Some((over, to)) =
                        vault_target(&self.cfg, feet, input.facing, input.forward_hit, input.top_hit)
                    {
                        return self.set(TraversalState::Vaulting { elapsed: 0.0, from: feet, over, to });
                    }
                }
                if !input.grounded {
                    if let Some(side) = wall_run_side(&self.cfg, input) {
                        return self.set(TraversalState::WallRun { side, elapsed: 0.0 });
                    }
                    if let Some(hand) = ledge_grab_point(
                        &self.cfg,
                        feet,
                        input.facing,
                        input.ledge_face_hit,
                        input.ledge_top_hit,
                    ) {
                        return self.set(TraversalState::LedgeHang { hand });
                    }
                    TraversalState::Airborne
                } else {
                    TraversalState::Grounded
                }
            }
        };
        self.state
    }

    fn set(&mut self, s: TraversalState) -> TraversalState {
        self.state = s;
        s
    }

    /// Hand grapple control to/from the grapple solver.
    pub fn set_grappling(&mut self, on: bool) {
        self.state = if on {
            TraversalState::Grappling
        } else {
            TraversalState::Airborne
        };
    }
}
