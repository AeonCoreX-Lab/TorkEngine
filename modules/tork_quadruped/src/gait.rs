//! Gait phase patterns. Each leg has a phase offset in the stride
//! cycle (0..1): walk = four-beat lateral sequence, trot =
//! diagonal pairs together, gallop = front pair / rear pair with
//! a suspension gap. Duty factor = fraction of the cycle a foot
//! spends on the ground (stance).

use crate::body::{FL, FR, RL, RR};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gait {
    Idle,
    Walk,
    Trot,
    Gallop,
}

impl Gait {
    /// Phase offset per leg [FL, FR, RL, RR].
    pub fn phase_offsets(self) -> [f32; 4] {
        match self {
            Gait::Idle => [0.0; 4],
            // Lateral-sequence walk: RL -> FL -> RR -> FR.
            Gait::Walk => {
                let mut o = [0.0; 4];
                o[RL] = 0.0;
                o[FL] = 0.25;
                o[RR] = 0.5;
                o[FR] = 0.75;
                o
            }
            // Diagonal pairs: FL+RR, FR+RL.
            Gait::Trot => {
                let mut o = [0.0; 4];
                o[FL] = 0.0;
                o[RR] = 0.0;
                o[FR] = 0.5;
                o[RL] = 0.5;
                o
            }
            // Rotary-ish gallop: rear pair, then front pair.
            Gait::Gallop => {
                let mut o = [0.0; 4];
                o[RL] = 0.0;
                o[RR] = 0.12;
                o[FL] = 0.5;
                o[FR] = 0.62;
                o
            }
        }
    }

    /// Fraction of cycle in stance (foot on ground).
    pub fn duty_factor(self) -> f32 {
        match self {
            Gait::Idle => 1.0,
            Gait::Walk => 0.75,
            Gait::Trot => 0.5,
            Gait::Gallop => 0.35,
        }
    }

    /// Typical speed range this gait suits, m/s (for auto-select).
    pub fn speed_range(self) -> (f32, f32) {
        match self {
            Gait::Idle => (0.0, 0.15),
            Gait::Walk => (0.15, 1.8),
            Gait::Trot => (1.8, 4.5),
            Gait::Gallop => (4.5, f32::INFINITY),
        }
    }

    pub fn for_speed(speed_m_s: f32) -> Gait {
        if speed_m_s < 0.15 {
            Gait::Idle
        } else if speed_m_s < 1.8 {
            Gait::Walk
        } else if speed_m_s < 4.5 {
            Gait::Trot
        } else {
            Gait::Gallop
        }
    }

    /// Foot lift height during swing, metres (scaled by caller
    /// with leg length if desired).
    pub fn lift_height_m(self) -> f32 {
        match self {
            Gait::Idle => 0.0,
            Gait::Walk => 0.08,
            Gait::Trot => 0.14,
            Gait::Gallop => 0.22,
        }
    }
}

/// Foot trajectory within one leg cycle.
/// `phase` 0..1 for this leg; returns (forward_offset, lift) in
/// units where forward_offset is -0.5..0.5 of stride length:
/// during stance the foot moves backward relative to the body at
/// ground speed (planted), during swing it swings forward with a
/// sine lift.
pub fn foot_cycle(phase: f32, duty_factor: f32) -> (f32, f32, bool) {
    let phase = phase.rem_euclid(1.0);
    if phase < duty_factor {
        // Stance: +0.5 (front) to -0.5 (back), on the ground.
        let t = phase / duty_factor.max(1e-6);
        (0.5 - t, 0.0, true)
    } else {
        // Swing: -0.5 back to +0.5, lifted.
        let t = (phase - duty_factor) / (1.0 - duty_factor).max(1e-6);
        let lift = (t * std::f32::consts::PI).sin();
        (-0.5 + t, lift, false)
    }
}
