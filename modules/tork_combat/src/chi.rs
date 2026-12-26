//! Chi telekinesis constraint: grab a body, hold it at a point
//! in front of the practitioner with a PD spring force, throw it
//! with an impulse. This layer computes forces/velocities; the
//! body itself lives on the default Jolt physics, which applies
//! them. The constraint breaks when the body is dragged beyond
//! `max_distance` or the required force exceeds `max_force`
//! (too heavy / snagged on geometry) instead of stretching
//! forever.

use crate::vec3::Vec3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChiConfig {
    /// Spring stiffness toward the hold point (N per metre).
    pub stiffness: f32,
    /// Velocity damping of the spring (N per m/s).
    pub damping: f32,
    /// Force ceiling; needing more breaks the hold.
    pub max_force: f32,
    /// Distance from hold point beyond which the hold breaks.
    pub max_distance: f32,
    /// Heaviest mass that can be grabbed at all (kg).
    pub max_mass: f32,
}

impl Default for ChiConfig {
    fn default() -> Self {
        ChiConfig {
            stiffness: 900.0,
            damping: 90.0,
            max_force: 4000.0,
            max_distance: 3.5,
            max_mass: 120.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChiState {
    Idle,
    Holding,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ChiEvent {
    Grabbed,
    GrabRefusedTooHeavy,
    /// Hold broke: body too far or force ceiling exceeded.
    Broke,
    Thrown,
    Released,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChiConstraint {
    pub config: ChiConfig,
    state: ChiState,
    held_mass: f32,
}

impl ChiConstraint {
    pub fn new(config: ChiConfig) -> Self {
        ChiConstraint { config, state: ChiState::Idle, held_mass: 0.0 }
    }

    pub fn state(&self) -> ChiState {
        self.state
    }

    pub fn is_holding(&self) -> bool {
        self.state == ChiState::Holding
    }

    /// Attempt to grab a body of `mass` kg.
    pub fn grab(&mut self, mass: f32) -> ChiEvent {
        if mass <= 0.0 || mass > self.config.max_mass {
            return ChiEvent::GrabRefusedTooHeavy;
        }
        self.state = ChiState::Holding;
        self.held_mass = mass;
        ChiEvent::Grabbed
    }

    /// Force to apply to the held body this step to pull it toward
    /// `hold_point` (gravity compensation included so the body
    /// hovers instead of sagging). Returns `(force, event)`; on
    /// `Broke` the constraint has released and force is zero.
    pub fn hold_force(
        &mut self,
        body_position: Vec3,
        body_velocity: Vec3,
        hold_point: Vec3,
        gravity: Vec3,
    ) -> (Vec3, Option<ChiEvent>) {
        if !self.is_holding() {
            return (Vec3::ZERO, None);
        }
        let offset = hold_point - body_position;
        if offset.length() > self.config.max_distance {
            self.release();
            return (Vec3::ZERO, Some(ChiEvent::Broke));
        }
        let spring = offset * self.config.stiffness - body_velocity * self.config.damping;
        // Cancel gravity on the held body: F = -m*g.
        let force = spring - gravity * self.held_mass;
        if force.length() > self.config.max_force {
            self.release();
            return (Vec3::ZERO, Some(ChiEvent::Broke));
        }
        (force, None)
    }

    /// Throw the held body: returns the velocity to impart
    /// (direction * power, power scaled down for heavy bodies)
    /// and releases the constraint. `None` when not holding.
    pub fn throw(&mut self, direction: Vec3, power: f32) -> Option<(Vec3, ChiEvent)> {
        if !self.is_holding() {
            return None;
        }
        let dir = direction.normalized();
        if dir == Vec3::ZERO {
            return None;
        }
        // Reference mass 20 kg throws at full power; heavier
        // bodies leave slower, lighter ones a bit faster (capped).
        let mass_factor = (20.0 / self.held_mass).sqrt().clamp(0.35, 1.6);
        let velocity = dir * (power.max(0.0) * mass_factor);
        self.release();
        Some((velocity, ChiEvent::Thrown))
    }

    pub fn release(&mut self) -> ChiEvent {
        self.state = ChiState::Idle;
        self.held_mass = 0.0;
        ChiEvent::Released
    }
}
