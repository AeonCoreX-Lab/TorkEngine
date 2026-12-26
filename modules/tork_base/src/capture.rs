//! Capture probability and seeded shake checks.
//!
//! Probability model (documented so designers can tune it):
//!
//! ```text
//! p = clamp(base_rate · device · health_factor · status · awareness
//!           · level_factor, 0.01, 0.95)
//! health_factor = 1 + 1.5·(1 − hp_fraction)   (1.0 full HP → 2.5 near faint)
//! ```
//!
//! A capture attempt runs up to four shake checks, each passing with
//! `p^(1/4)`, so the overall success rate is exactly `p` while the
//! player still gets the tense shake-by-shake feedback. Rolls come
//! from a seeded splitmix64 stream: same seed + same params = same
//! outcome, which makes captures reproducible in replays/tests.

use crate::{clamp_f64, Rng};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusEffect {
    None,
    Poisoned,
    Burned,
    Paralyzed,
    Asleep,
    Frozen,
}

impl StatusEffect {
    pub fn multiplier(self) -> f64 {
        match self {
            StatusEffect::None => 1.0,
            StatusEffect::Poisoned | StatusEffect::Burned => 1.2,
            StatusEffect::Paralyzed => 1.5,
            StatusEffect::Asleep | StatusEffect::Frozen => 2.0,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct CaptureParams {
    /// Species base capture rate, 0..1 (rare species are low).
    pub base_rate: f64,
    /// Remaining health fraction 0..1.
    pub health_fraction: f64,
    pub status: StatusEffect,
    /// Capture-device tier multiplier (1.0 basic sphere, up to ~2.5).
    pub device_multiplier: f64,
    /// Thrown from behind / target unaware.
    pub unaware: bool,
    /// Target level minus player level (higher target = harder).
    pub level_difference: i32,
}

impl Default for CaptureParams {
    fn default() -> Self {
        CaptureParams {
            base_rate: 0.45,
            health_fraction: 1.0,
            status: StatusEffect::None,
            device_multiplier: 1.0,
            unaware: false,
            level_difference: 0,
        }
    }
}

/// Overall capture probability, clamped to [0.01, 0.95]: never
/// impossible, never guaranteed.
pub fn capture_probability(params: &CaptureParams) -> f64 {
    let hp = clamp_f64(params.health_fraction, 0.0, 1.0);
    let health_factor = 1.0 + 1.5 * (1.0 - hp);
    let awareness = if params.unaware { 1.3 } else { 1.0 };
    // Each level above the player costs 3%, each below gains 2%,
    // bounded so level never dominates the other factors.
    let level_factor = clamp_f64(
        1.0 - 0.03 * params.level_difference.max(0) as f64
            + 0.02 * (-params.level_difference).max(0) as f64,
        0.5,
        1.4,
    );
    clamp_f64(
        clamp_f64(params.base_rate, 0.0, 1.0)
            * clamp_f64(params.device_multiplier, 0.1, 4.0)
            * health_factor
            * params.status.multiplier()
            * awareness
            * level_factor,
        0.01,
        0.95,
    )
}

/// Expected number of devices to capture (geometric mean 1/p).
pub fn expected_attempts(params: &CaptureParams) -> f64 {
    1.0 / capture_probability(params)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptureOutcome {
    pub captured: bool,
    /// Shake checks passed before escape (4 = captured).
    pub shakes: u8,
}

/// One seeded capture attempt: four shake checks at `p^(1/4)` each.
pub fn attempt_capture(params: &CaptureParams, seed: u64) -> CaptureOutcome {
    let p = capture_probability(params);
    let shake_p = p.powf(0.25);
    let mut rng = Rng::new(seed);
    let mut shakes = 0u8;
    for _ in 0..4 {
        if rng.chance(shake_p) {
            shakes += 1;
        } else {
            break;
        }
    }
    CaptureOutcome {
        captured: shakes == 4,
        shakes,
    }
}
