//! Dynamic grapple anchor finder: score candidate anchor points
//! (crane tips, gargoyle heads, beams — whatever the level marks
//! or a physics sweep returns) and pick the best one for the
//! player's current position, facing, and velocity.

use crate::vec3::{clamp, clamp01, finite, Vec3};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnchorCandidate {
    pub id: u32,
    pub position: Vec3,
    /// Surface normal at the anchor (for a grapple that must stick
    /// to a face); `Vec3::UP` for free-hanging points.
    pub normal: Vec3,
    /// Line-of-sight blocked (from the caller's raycast).
    pub occluded: bool,
    /// Anchor itself moving (crane load): still usable, scored down.
    pub moving: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnchorConfig {
    pub min_range: f32,
    pub max_range: f32,
    /// Ideal anchor height above the player, and tolerance around it.
    pub ideal_height_above: f32,
    pub height_tolerance: f32,
    /// Half-angle of the aim cone around facing, in cosine terms:
    /// candidates with `dot(dir, facing)` below this are rejected.
    pub min_facing_dot: f32,
    pub weights: AnchorWeights,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnchorWeights {
    pub facing: f32,
    pub height: f32,
    pub distance: f32,
    /// Bonus for anchors ahead of the velocity vector (swing keeps
    /// momentum instead of killing it).
    pub momentum: f32,
}
impl Default for AnchorConfig {
    fn default() -> Self {
        Self {
            min_range: 4.0,
            max_range: 45.0,
            ideal_height_above: 8.0,
            height_tolerance: 10.0,
            min_facing_dot: 0.2,
            weights: AnchorWeights { facing: 3.0, height: 2.0, distance: 1.0, momentum: 2.0 },
        }
    }
}

/// Score one candidate; `None` = rejected outright (occluded, out
/// of range, behind the aim cone, or below the player).
pub fn score_anchor(
    cfg: &AnchorConfig,
    player_pos: Vec3,
    facing: Vec3,
    velocity: Vec3,
    candidate: &AnchorCandidate,
) -> Option<f32> {
    if candidate.occluded {
        return None;
    }
    let to = candidate.position.sub(player_pos);
    let dist = to.length();
    if !dist.is_finite() || dist < cfg.min_range.max(0.0) || dist > cfg.max_range.max(cfg.min_range) {
        return None;
    }
    if to.y < 0.5 {
        return None; // grappling downward is a fall, not a swing
    }
    let dir = to.scale(1.0 / dist);
    let fwd = facing.horizontal_dir(Vec3::new(0.0, 0.0, 1.0));
    let facing_dot = dir.horizontal_dir(fwd).dot(fwd);
    if facing_dot < clamp(cfg.min_facing_dot, -1.0, 1.0) {
        return None;
    }
    let w = &cfg.weights;
    let facing_score = clamp01((facing_dot + 1.0) * 0.5);
    let height_err = (to.y - finite(cfg.ideal_height_above)).abs();
    let height_score = clamp01(1.0 - height_err / cfg.height_tolerance.max(0.1));
    // Prefer mid-range anchors: too close gives no swing arc.
    let range_span = (cfg.max_range - cfg.min_range).max(0.1);
    let distance_score = clamp01(1.0 - (dist - cfg.min_range) / range_span);
    let speed = velocity.horizontal_length();
    let momentum_score = if speed > 0.5 {
        let vel_dir = velocity.horizontal_dir(fwd);
        clamp01((dir.horizontal_dir(fwd).dot(vel_dir) + 1.0) * 0.5)
    } else {
        0.5 // neutral when stationary
    };
    let mut score = w.facing.max(0.0) * facing_score
        + w.height.max(0.0) * height_score
        + w.distance.max(0.0) * distance_score
        + w.momentum.max(0.0) * momentum_score;
    if candidate.moving {
        score *= 0.85;
    }
    Some(score)
}

/// Best candidate by score, ties broken by lowest id (stable).
pub fn find_best_anchor(
    cfg: &AnchorConfig,
    player_pos: Vec3,
    facing: Vec3,
    velocity: Vec3,
    candidates: &[AnchorCandidate],
) -> Option<(u32, f32)> {
    let mut best: Option<(u32, f32)> = None;
    for c in candidates {
        if let Some(score) = score_anchor(cfg, player_pos, facing, velocity, c) {
            let better = match best {
                None => true,
                Some((bid, bs)) => score > bs || (score == bs && c.id < bid),
            };
            if better {
                best = Some((c.id, score));
            }
        }
    }
    best
}
