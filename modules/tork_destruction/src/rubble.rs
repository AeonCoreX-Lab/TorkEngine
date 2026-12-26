//! Rubble piles as gameplay cover.
//!
//! When parts collapse they do not vanish: their volume becomes a
//! rubble pile on the ground where they fell. Pile height decides
//! the cover rating (prone / crouched / standing), so blowing a
//! wall down trades a standing-height wall for a crouch-height
//! pile — the position stays usable, just weaker. Nearby piles
//! merge into one bigger pile instead of stacking infinitely.
//!
//! Placement is deterministic: the centre is the volume-weighted
//! centroid of the fallen parts plus a small hash-based offset
//! derived from the part ids (same collapse = same pile, on every
//! client, without networking the jitter).

use crate::part::Part;
use crate::vec3::Vec3;

/// How much of a standing soldier a pile hides.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CoverRating {
    None,
    /// Prone / low cover (~0.4 m).
    Low,
    /// Crouched cover (~0.9 m).
    Crouched,
    /// Standing cover (~1.4 m+).
    Standing,
}

impl CoverRating {
    pub fn from_height(height: f32) -> Self {
        if height >= 1.4 {
            CoverRating::Standing
        } else if height >= 0.9 {
            CoverRating::Crouched
        } else if height >= 0.4 {
            CoverRating::Low
        } else {
            CoverRating::None
        }
    }
}

/// Fraction of a part's solid volume that survives as loose
/// rubble (the rest is dust, voids and pieces thrown clear).
pub const RUBBLE_PACKING: f32 = 0.6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RubblePile {
    pub id: u32,
    /// Ground centre (y = ground height supplied by the caller).
    pub center: Vec3,
    pub radius: f32,
    pub height: f32,
    /// Loose-rubble volume in cubic metres.
    pub volume: f32,
    pub cover: CoverRating,
}

impl RubblePile {
    fn recompute(&mut self) {
        // Spread volume over the footprint disc; height is what
        // is left. Radius grows slowly with volume so big piles
        // get taller, not just wider.
        self.radius = (0.8 + (self.volume / std::f32::consts::PI).sqrt() * 0.55).max(0.8);
        let area = std::f32::consts::PI * self.radius * self.radius;
        self.height = if area > 0.0 {
            (self.volume / area).clamp(0.0, 2.2)
        } else {
            0.0
        };
        self.cover = CoverRating::from_height(self.height);
    }

    /// Build a pile from fallen parts. `ground_y` is the terrain
    /// height under the collapse. Returns `None` for no parts or
    /// zero total volume.
    pub fn from_parts(id: u32, parts: &[&Part], ground_y: f32) -> Option<Self> {
        if parts.is_empty() {
            return None;
        }
        let mut volume = 0.0f32;
        let mut centroid = Vec3::ZERO;
        let mut hash: u32 = 0x9E37_79B9;
        for part in parts {
            let v = part.volume() * RUBBLE_PACKING;
            volume += v;
            centroid = centroid + Vec3::new(part.position.x, 0.0, part.position.z) * v;
            // FNV-1a style mix of ids for the deterministic offset.
            hash ^= part.id.wrapping_add(0x85EB_CA6B);
            hash = hash.wrapping_mul(0x0100_0193);
        }
        if volume <= 0.0 {
            return None;
        }
        centroid = centroid * (1.0 / volume);
        // ±0.3 m deterministic scatter so piles do not all sit on
        // exact part centroids.
        let ox = ((hash & 0xFF) as f32 / 255.0 - 0.5) * 0.6;
        let oz = (((hash >> 8) & 0xFF) as f32 / 255.0 - 0.5) * 0.6;
        let mut pile = RubblePile {
            id,
            center: Vec3::new(centroid.x + ox, ground_y, centroid.z + oz),
            radius: 0.8,
            height: 0.0,
            volume,
            cover: CoverRating::None,
        };
        pile.recompute();
        Some(pile)
    }

    /// Does this pile cover a point on the ground?
    pub fn covers(&self, point: Vec3) -> bool {
        let d = Vec3::new(point.x - self.center.x, 0.0, point.z - self.center.z);
        d.length() <= self.radius
    }
}

/// All rubble piles in an area, with merging.
#[derive(Clone, Debug, Default)]
pub struct RubbleField {
    piles: Vec<RubblePile>,
    next_id: u32,
}

impl RubbleField {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn piles(&self) -> &[RubblePile] {
        &self.piles
    }

    /// Add the rubble from a set of fallen parts. If the new pile
    /// overlaps an existing one (centres within half the summed
    /// radii), they merge: volumes add, centre shifts toward the
    /// heavier pile, height/cover recompute. Returns the id of
    /// the resulting pile, or `None` if there was no rubble.
    pub fn add_collapse(&mut self, parts: &[&Part], ground_y: f32) -> Option<u32> {
        let id = self.next_id;
        let pile = RubblePile::from_parts(id, parts, ground_y)?;
        self.next_id += 1;
        for existing in self.piles.iter_mut() {
            let reach = (existing.radius + pile.radius) * 0.5;
            let d = Vec3::new(
                pile.center.x - existing.center.x,
                0.0,
                pile.center.z - existing.center.z,
            )
            .length();
            if d <= reach {
                let total = existing.volume + pile.volume;
                existing.center = existing.center.lerp(pile.center, pile.volume / total);
                existing.volume = total;
                existing.recompute();
                return Some(existing.id);
            }
        }
        self.piles.push(pile);
        Some(id)
    }

    /// Best cover rating available at a ground point.
    pub fn cover_at(&self, point: Vec3) -> CoverRating {
        self.piles
            .iter()
            .filter(|p| p.covers(point))
            .map(|p| p.cover)
            .max()
            .unwrap_or(CoverRating::None)
    }

    /// Piles tall enough to block ground movement (need a climb /
    /// vault or a detour).
    pub fn blocking_piles(&self) -> Vec<&RubblePile> {
        self.piles.iter().filter(|p| p.height >= 0.9).collect()
    }
}
