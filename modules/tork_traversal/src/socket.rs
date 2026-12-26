//! Prop-to-physics socket: a world prop (crate, barrel, throwable)
//! moves between being static scenery, a dynamic physics body, and
//! held by the player. The socket owns the state rules — when a
//! static prop wakes, who may grab it, when a thrown prop settles
//! back to static so the physics solver can sleep it — while the
//! actual body lives in the physics engine.

use crate::vec3::{clamp, finite, Vec3};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PropState {
    /// Baked into the static world; no solver cost.
    Static,
    /// Live physics body.
    Dynamic { velocity: Vec3 },
    /// Attached to the player's hand socket.
    Held { holder: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PropSocket {
    pub state: PropState,
    pub mass: f32,
    /// Impulse magnitude needed to wake a static prop.
    pub wake_impulse: f32,
    /// Heavier than this cannot be held (only pushed/dynamic).
    pub max_held_mass: f32,
    /// Below this speed (while grounded) a dynamic prop settles.
    pub settle_speed: f32,
    pub settle_time: f32,
    settled_for: f32,
}

impl PropSocket {
    pub fn new(mass: f32) -> Self {
        Self {
            state: PropState::Static,
            mass: finite(mass).max(0.01),
            wake_impulse: 2.0,
            max_held_mass: 25.0,
            settle_speed: 0.15,
            settle_time: 0.75,
            settled_for: 0.0,
        }
    }

    /// An impact/impulse hits the prop. Returns true if it woke.
    /// Held props ignore impulses (the hand owns them).
    pub fn apply_impulse(&mut self, impulse: Vec3) -> bool {
        match self.state {
            PropState::Held { .. } => false,
            PropState::Dynamic { velocity } => {
                self.state = PropState::Dynamic {
                    velocity: velocity.add(impulse.scale(1.0 / self.mass)),
                };
                self.settled_for = 0.0;
                true
            }
            PropState::Static => {
                if impulse.length() >= self.wake_impulse.max(0.0) {
                    self.state = PropState::Dynamic {
                        velocity: impulse.scale(1.0 / self.mass),
                    };
                    self.settled_for = 0.0;
                    true
                } else {
                    false
                }
            }
        }
    }

    /// Player grabs the prop. Fails when too heavy, already held,
    /// or (for a fast-moving dynamic prop) moving too fast to catch.
    pub fn grab(&mut self, holder: u32) -> bool {
        if self.mass > self.max_held_mass {
            return false;
        }
        match self.state {
            PropState::Held { .. } => false,
            PropState::Dynamic { velocity } if velocity.length() > 6.0 => false,
            _ => {
                self.state = PropState::Held { holder };
                self.settled_for = 0.0;
                true
            }
        }
    }

    /// Release/throw with the hand's velocity. Held -> Dynamic.
    pub fn release(&mut self, throw_velocity: Vec3) -> bool {
        match self.state {
            PropState::Held { .. } => {
                self.state = PropState::Dynamic { velocity: throw_velocity };
                self.settled_for = 0.0;
                true
            }
            _ => false,
        }
    }

    /// Per-tick update for dynamic props: track settling. The
    /// caller supplies the body's current velocity and grounded
    /// flag from physics; when slow+grounded long enough the prop
    /// returns to Static so it leaves the solver. Returns true on
    /// the tick it settles.
    pub fn update(&mut self, dt: f32, body_velocity: Vec3, grounded: bool) -> bool {
        match self.state {
            PropState::Dynamic { .. } => {
                self.state = PropState::Dynamic { velocity: body_velocity };
                if grounded && body_velocity.length() <= self.settle_speed.max(0.0) {
                    self.settled_for += clamp(dt, 0.0, 0.1);
                    if self.settled_for >= self.settle_time.max(0.0) {
                        self.state = PropState::Static;
                        self.settled_for = 0.0;
                        return true;
                    }
                } else {
                    self.settled_for = 0.0;
                }
                false
            }
            _ => false,
        }
    }

    pub fn is_static(&self) -> bool {
        matches!(self.state, PropState::Static)
    }
    pub fn is_held_by(&self, holder: u32) -> bool {
        matches!(self.state, PropState::Held { holder: h } if h == holder)
    }
}
