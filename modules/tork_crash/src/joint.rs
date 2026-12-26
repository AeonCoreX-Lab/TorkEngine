//! Breakable joints: instant overload failure plus fatigue.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JointState {
    Intact,
    /// Fatigue damage is accumulating but the joint still holds.
    Fatiguing,
    Broken,
}

/// A joint (door hinge, bumper mount, wheel hub...) with force and
/// torque limits. Load past the combined limit breaks it instantly;
/// sustained load above the yield fraction accumulates fatigue
/// damage until it fails.
#[derive(Clone, Copy, Debug)]
pub struct BreakableJoint {
    pub break_force_n: f32,
    pub break_torque_nm: f32,
    /// Stress ratio above which fatigue accumulates, 0..1.
    pub yield_fraction: f32,
    /// Fatigue damage per second per unit of excess stress ratio.
    pub fatigue_rate: f32,
    damage: f32,
    broken: bool,
}

impl BreakableJoint {
    pub fn new(break_force_n: f32, break_torque_nm: f32) -> BreakableJoint {
        BreakableJoint {
            break_force_n,
            break_torque_nm,
            yield_fraction: 0.7,
            fatigue_rate: 0.5,
            damage: 0.0,
            broken: false,
        }
    }

    /// Combined stress ratio: sqrt((F/Fb)^2 + (T/Tb)^2). 1.0 is the
    /// failure limit.
    pub fn stress_ratio(&self, force_n: f32, torque_nm: f32) -> f32 {
        let f = force_n.abs() / self.break_force_n.max(1e-6);
        let t = torque_nm.abs() / self.break_torque_nm.max(1e-6);
        (f * f + t * t).sqrt()
    }

    pub fn is_broken(&self) -> bool {
        self.broken
    }

    /// Accumulated fatigue damage, 0..1.
    pub fn damage(&self) -> f32 {
        self.damage
    }

    /// Remaining strength fraction: 1 = new, 0 = broken.
    pub fn remaining_strength(&self) -> f32 {
        if self.broken {
            0.0
        } else {
            1.0 - self.damage
        }
    }

    /// Apply a load for `dt` seconds. Returns the joint state.
    pub fn apply_load(&mut self, force_n: f32, torque_nm: f32, dt: f32) -> JointState {
        if self.broken {
            return JointState::Broken;
        }
        let ratio = self.stress_ratio(force_n, torque_nm);
        if ratio >= 1.0 {
            self.broken = true;
            self.damage = 1.0;
            return JointState::Broken;
        }
        if ratio > self.yield_fraction && dt > 0.0 {
            self.damage += (ratio - self.yield_fraction) * self.fatigue_rate * dt;
            if self.damage >= 1.0 {
                self.damage = 1.0;
                self.broken = true;
                return JointState::Broken;
            }
            return JointState::Fatiguing;
        }
        JointState::Intact
    }

    /// Force-break (scripted detach, explosion...).
    pub fn break_now(&mut self) {
        self.broken = true;
        self.damage = 1.0;
    }

    /// Restore to new (repair/respawn).
    pub fn reset(&mut self) {
        self.broken = false;
        self.damage = 0.0;
    }
}
