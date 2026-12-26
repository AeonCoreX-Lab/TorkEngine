//! Environment query (EQS): generate candidate points (grid or
//! rings around a centre), score each by weighted tests
//! (distance to querier, cover from a threat, visibility of a
//! target, distance from threat), and pick the best. The classic
//! uses: find cover, flank position, flee point, ambush spot.

use crate::geometry::{Segment, Vec2};
use crate::sight::line_of_sight;

#[derive(Clone, Copy, Debug)]
pub struct EqContext {
    pub querier: Vec2,
    /// Who we want cover from / distance from, if anyone.
    pub threat: Option<Vec2>,
    /// Who we want line-of-sight to, if anyone.
    pub target: Option<Vec2>,
}

#[derive(Clone, Copy, Debug)]
pub struct EqWeights {
    /// Prefer points near the querier (negative = prefer far).
    pub near_querier: f32,
    /// Prefer points the threat cannot see (cover).
    pub cover_from_threat: f32,
    /// Prefer points that can see the target.
    pub sees_target: f32,
    /// Prefer points far from the threat.
    pub far_from_threat: f32,
    /// Distance scale for normalisation, metres.
    pub distance_scale_m: f32,
}

impl Default for EqWeights {
    fn default() -> Self {
        EqWeights {
            near_querier: 1.0,
            cover_from_threat: 2.0,
            sees_target: 1.0,
            far_from_threat: 0.5,
            distance_scale_m: 20.0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ScoredPoint {
    pub position: Vec2,
    pub score: f32,
    /// Candidate index (deterministic tie-break).
    pub index: usize,
}

/// Grid of candidates centred on `centre`, `extent_m` half-size,
/// `spacing_m` apart. Includes the centre row/column.
pub fn generate_grid(centre: Vec2, extent_m: f32, spacing_m: f32) -> Vec<Vec2> {
    let spacing = spacing_m.max(0.01);
    let steps = (extent_m / spacing).floor() as i32;
    let mut out = Vec::new();
    for ix in -steps..=steps {
        for iy in -steps..=steps {
            out.push(centre + Vec2::new(ix as f32 * spacing, iy as f32 * spacing));
        }
    }
    out
}

/// Concentric rings around `centre`: `rings` radii up to
/// `max_radius_m`, `points_per_ring` each, plus the centre.
pub fn generate_ring(centre: Vec2, max_radius_m: f32, rings: usize, points_per_ring: usize) -> Vec<Vec2> {
    let mut out = vec![centre];
    for r in 1..=rings.max(1) {
        let radius = max_radius_m * r as f32 / rings.max(1) as f32;
        // Offset alternate rings by half a step for even coverage.
        let offset = if r % 2 == 0 {
            std::f32::consts::PI / points_per_ring.max(1) as f32
        } else {
            0.0
        };
        for i in 0..points_per_ring.max(1) {
            let angle = offset + i as f32 / points_per_ring.max(1) as f32 * std::f32::consts::TAU;
            out.push(centre + Vec2::new(angle.cos(), angle.sin()).scale(radius));
        }
    }
    out
}

fn score_point(
    ctx: &EqContext,
    weights: &EqWeights,
    occluders: &[Segment],
    point: Vec2,
) -> f32 {
    let scale = weights.distance_scale_m.max(0.01);
    let mut score = 0.0f32;
    // Near querier: 1 at querier, 0 at distance_scale, negative beyond.
    score += weights.near_querier * (1.0 - point.distance(ctx.querier) / scale);
    if let Some(threat) = ctx.threat {
        if !line_of_sight(threat, point, occluders) {
            score += weights.cover_from_threat;
        }
        score += weights.far_from_threat * (point.distance(threat) / scale).min(2.0);
    }
    if let Some(target) = ctx.target {
        if line_of_sight(point, target, occluders) {
            score += weights.sees_target;
        }
    }
    score
}

/// Score all candidates, best first (ties by candidate index).
pub fn score_all(
    ctx: &EqContext,
    weights: &EqWeights,
    occluders: &[Segment],
    candidates: &[Vec2],
) -> Vec<ScoredPoint> {
    let mut scored: Vec<ScoredPoint> = candidates
        .iter()
        .enumerate()
        .map(|(index, &position)| ScoredPoint {
            position,
            score: score_point(ctx, weights, occluders, position),
            index,
        })
        .collect();
    scored.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.index.cmp(&b.index))
    });
    scored
}

/// Best candidate, if any. `min_score` filters out junk points
/// (e.g. no cover anywhere => return None, AI does something else).
pub fn best_point(
    ctx: &EqContext,
    weights: &EqWeights,
    occluders: &[Segment],
    candidates: &[Vec2],
    min_score: f32,
) -> Option<ScoredPoint> {
    score_all(ctx, weights, occluders, candidates)
        .into_iter()
        .next()
        .filter(|p| p.score >= min_score)
}
