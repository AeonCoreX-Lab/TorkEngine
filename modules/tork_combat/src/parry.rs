//! Parry/deflect timing. A parry input opens a short active
//! window; an incoming strike landing inside the first slice of
//! the window is a perfect parry (full deflect, attacker
//! staggered), inside the rest a normal parry (reduced damage /
//! knockback), outside it a miss — early whiffs and late inputs
//! are distinguished so UI/teaching can say which happened.

use crate::vec3::Vec3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParryOutcome {
    Perfect,
    Normal,
    /// Input came before the strike arrived (window already over
    /// or strike lands after the window closes).
    TooEarly,
    /// Input came after the strike had already connected.
    TooLate,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParryWindow {
    /// Seconds from input that count as perfect.
    pub perfect_window: f32,
    /// Total active seconds from input.
    pub active_window: f32,
    /// Seconds after the window before another parry can start.
    pub recovery: f32,
    /// Time since the last parry input; None = never / ready.
    since_input: Option<f32>,
}

impl Default for ParryWindow {
    fn default() -> Self {
        ParryWindow {
            perfect_window: 0.09,
            active_window: 0.22,
            recovery: 0.35,
            since_input: None,
        }
    }
}

impl ParryWindow {
    pub fn new(perfect_window: f32, active_window: f32, recovery: f32) -> Self {
        ParryWindow {
            perfect_window: perfect_window.max(0.0),
            active_window: active_window.max(perfect_window.max(0.0)),
            recovery: recovery.max(0.0),
            since_input: None,
        }
    }

    pub fn ready(&self) -> bool {
        match self.since_input {
            None => true,
            Some(t) => t >= self.active_window + self.recovery,
        }
    }

    pub fn is_active(&self) -> bool {
        matches!(self.since_input, Some(t) if t <= self.active_window)
    }

    /// Register a parry input. Returns false (input eaten) when
    /// still recovering — mashing does not extend the window.
    pub fn press(&mut self) -> bool {
        if !self.ready() {
            return false;
        }
        self.since_input = Some(0.0);
        true
    }

    pub fn tick(&mut self, dt: f32) {
        if let Some(t) = self.since_input {
            self.since_input = Some(t + dt.max(0.0));
        }
    }

    /// Judge a strike connecting right now against the window.
    /// With no input at all the strike is unopposed: `TooLate`
    /// (the defender never reacted).
    pub fn judge_strike(&self) -> ParryOutcome {
        match self.since_input {
            None => ParryOutcome::TooLate,
            Some(t) if t <= self.perfect_window => ParryOutcome::Perfect,
            Some(t) if t <= self.active_window => ParryOutcome::Normal,
            Some(_) => ParryOutcome::TooEarly,
        }
    }
}

/// Deflect direction for a parried strike/projectile: reflect the
/// incoming velocity about the defender's facing normal, keeping
/// `speed_factor` of the speed (perfect parry ~1.0, normal less).
pub fn deflect_velocity(incoming: Vec3, facing_normal: Vec3, speed_factor: f32) -> Vec3 {
    let n = facing_normal.normalized();
    if n == Vec3::ZERO {
        return incoming * speed_factor.max(0.0);
    }
    incoming.reflect(n) * speed_factor.max(0.0)
}
