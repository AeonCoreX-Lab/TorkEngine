//! Hearing: loudness falls off with distance (inverse-square
//! intensity), occluders muffle. A sound is audible when its
//! perceived loudness crosses the listener's threshold.

use crate::geometry::{segments_intersect, Segment, Vec2};

#[derive(Clone, Copy, Debug)]
pub struct Hearing {
    /// Minimum perceived loudness (same units as source loudness
    /// at 1 m) that registers.
    pub threshold: f32,
    /// Loudness multiplier per occluder segment crossed.
    pub occlusion_factor: f32,
    /// Hard cap: nothing is heard beyond this, however loud.
    pub max_range_m: f32,
}

impl Default for Hearing {
    fn default() -> Self {
        Hearing {
            threshold: 0.02,
            occlusion_factor: 0.45,
            max_range_m: 80.0,
        }
    }
}

/// Perceived loudness of a source with `source_loudness` (its
/// loudness at 1 m) heard at `listener`.
pub fn perceived_loudness(
    hearing: &Hearing,
    listener: Vec2,
    source: Vec2,
    source_loudness: f32,
    occluders: &[Segment],
) -> f32 {
    let dist = listener.distance(source);
    if dist > hearing.max_range_m {
        return 0.0;
    }
    // Inverse-square intensity, clamped inside 1 m.
    let mut loudness = source_loudness / dist.max(1.0).powi(2);
    for seg in occluders {
        if segments_intersect(listener, source, seg.a, seg.b) {
            loudness *= hearing.occlusion_factor;
        }
    }
    loudness
}

pub fn audible(
    hearing: &Hearing,
    listener: Vec2,
    source: Vec2,
    source_loudness: f32,
    occluders: &[Segment],
) -> bool {
    perceived_loudness(hearing, listener, source, source_loudness, occluders)
        >= hearing.threshold
}

/// How precisely the listener can place the sound: 1 = exact
/// position known, 0 = direction only. Louder = more precise.
pub fn localisation_quality(perceived: f32, threshold: f32) -> f32 {
    if perceived <= threshold {
        return 0.0;
    }
    ((perceived / threshold).ln() / 6.0).clamp(0.0, 1.0)
}
