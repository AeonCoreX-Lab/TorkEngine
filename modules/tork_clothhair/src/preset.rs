//! Starting-point presets. These are tuning seeds, not magic
//! numbers: every character still needs per-costume adjustment.

use crate::chain::ChainConfig;
use crate::vec3::Vec3;

/// Long robe / skirt panel / sash chain: long segments, soft
/// stiffness so it flows, strong wind response, light damping so
/// it keeps swaying after a turn.
pub fn robe() -> ChainConfig {
    ChainConfig {
        segment_length: 0.18,
        stiffness: 0.55,
        damping: 0.96,
        iterations: 3,
        gravity: Vec3::new(0.0, -9.8, 0.0),
        wind_factor: 1.4,
        skin: 0.01,
    }
}

/// Hair strand / ponytail chain: short segments, stiff so it holds
/// its shape, heavier damping so it settles quickly, weak wind
/// response (hair mass vs area).
pub fn hair() -> ChainConfig {
    ChainConfig {
        segment_length: 0.06,
        stiffness: 0.95,
        damping: 0.85,
        iterations: 4,
        gravity: Vec3::new(0.0, -9.8, 0.0),
        wind_factor: 0.35,
        skin: 0.004,
    }
}

/// Heavy braid / tassel: medium segments, very stiff, strong
/// damping, almost no wind response.
pub fn braid() -> ChainConfig {
    ChainConfig {
        segment_length: 0.09,
        stiffness: 1.0,
        damping: 0.78,
        iterations: 4,
        gravity: Vec3::new(0.0, -12.0, 0.0),
        wind_factor: 0.12,
        skin: 0.006,
    }
}
