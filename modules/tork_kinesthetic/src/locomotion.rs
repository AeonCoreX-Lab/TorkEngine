//! Crouch-sprint and combat-roll locomotion states.
//!
//! The in-between gaits of a tactical shooter, as a deterministic
//! state machine the movement/animation layers read from:
//!
//! ```text
//! Standing <-> Crouching <-> CrouchSprinting (fast, low, loud-ish)
//! Standing <-> Sprinting
//! any grounded state --roll--> Rolling --(duration)--> Crouching|Standing
//! ```
//!
//! Rules that matter tactically: crouch-sprint is faster than a
//! crouch walk and keeps the low profile but drains stamina
//! fastest and makes more noise; the combat roll locks its
//! direction at launch, costs a chunk of stamina up front, cannot
//! fire, and has a mid-roll evasion window (damage factor) with
//! vulnerable start/recovery; sprinting to empty triggers an
//! exhausted lockout with hysteresis so players cannot flicker
//! sprint at 1 stamina.
//!
//! This layer owns no position: it reports speed, capsule height,
//! noise and damage factors; the character controller integrates.

use crate::vec3::Vec3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LocoConfig {
    pub walk_speed: f32,
    pub crouch_speed: f32,
    pub crouch_sprint_speed: f32,
    pub sprint_speed: f32,
    pub roll_speed: f32,
    pub roll_duration: f32,
    pub roll_stamina_cost: f32,
    pub sprint_drain: f32,
    pub crouch_sprint_drain: f32,
    pub stamina_regen: f32,
    pub max_stamina: f32,
    /// Stamina must recover past this to sprint again after
    /// hitting empty (exhaustion hysteresis).
    pub exhausted_recover_at: f32,
}

impl Default for LocoConfig {
    fn default() -> Self {
        Self {
            walk_speed: 4.5,
            crouch_speed: 2.2,
            // Faster than walking, slower than upright sprint:
            // the point is a low profile without giving up pace.
            crouch_sprint_speed: 5.0,
            sprint_speed: 6.6,
            roll_speed: 7.0,
            roll_duration: 0.65,
            roll_stamina_cost: 25.0,
            sprint_drain: 11.0,
            crouch_sprint_drain: 16.0,
            stamina_regen: 14.0,
            max_stamina: 100.0,
            exhausted_recover_at: 20.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocoState {
    Standing,
    Crouching,
    CrouchSprinting,
    Sprinting,
    Rolling,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocoEvent {
    StateChanged { from: LocoState, to: LocoState },
    RollStarted,
    RollEnded,
    Exhausted,
    Recovered,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct LocoInput {
    pub moving: bool,
    pub want_crouch: bool,
    pub want_sprint: bool,
    /// Edge-triggered by the caller (pressed this tick).
    pub roll_pressed: bool,
    /// Desired move direction (world, normalised by the machine).
    /// Locked in as the roll direction at launch.
    pub move_dir: Vec3,
}

#[derive(Clone, Debug)]
pub struct Locomotion {
    pub config: LocoConfig,
    state: LocoState,
    stamina: f32,
    exhausted: bool,
    roll_time: f32,
    roll_dir: Vec3,
}

impl Locomotion {
    pub fn new(config: LocoConfig) -> Self {
        Self {
            stamina: config.max_stamina,
            config,
            state: LocoState::Standing,
            exhausted: false,
            roll_time: 0.0,
            roll_dir: Vec3::ZERO,
        }
    }

    pub fn state(&self) -> LocoState {
        self.state
    }

    pub fn stamina(&self) -> f32 {
        self.stamina
    }

    pub fn is_exhausted(&self) -> bool {
        self.exhausted
    }

    pub fn speed(&self) -> f32 {
        match self.state {
            LocoState::Standing => self.config.walk_speed,
            LocoState::Crouching => self.config.crouch_speed,
            LocoState::CrouchSprinting => self.config.crouch_sprint_speed,
            LocoState::Sprinting => self.config.sprint_speed,
            LocoState::Rolling => {
                // Ease out over the roll: fast launch, soft end.
                let t = (self.roll_time / self.config.roll_duration).clamp(0.0, 1.0);
                self.config.roll_speed * (1.0 - 0.55 * t)
            }
        }
    }

    /// Character capsule height in metres for the current state.
    pub fn capsule_height(&self) -> f32 {
        match self.state {
            LocoState::Standing | LocoState::Sprinting => 1.8,
            LocoState::Crouching => 1.15,
            LocoState::CrouchSprinting => 1.25,
            LocoState::Rolling => 0.85,
        }
    }

    /// Footstep noise multiplier for AI hearing.
    pub fn noise_factor(&self) -> f32 {
        match self.state {
            LocoState::Crouching => 0.35,
            LocoState::Standing => 0.8,
            LocoState::CrouchSprinting => 0.9,
            LocoState::Rolling => 1.0,
            LocoState::Sprinting => 1.3,
        }
    }

    /// Incoming-damage multiplier: the mid-roll evasion window.
    /// Start and recovery frames of the roll are fully vulnerable.
    pub fn damage_factor(&self) -> f32 {
        if self.state != LocoState::Rolling {
            return 1.0;
        }
        let t = self.roll_time / self.config.roll_duration;
        if (0.15..=0.7).contains(&t) {
            0.25
        } else {
            1.0
        }
    }

    pub fn can_fire(&self) -> bool {
        self.state != LocoState::Rolling
    }

    /// Locked roll direction (zero when not rolling).
    pub fn roll_direction(&self) -> Vec3 {
        if self.state == LocoState::Rolling {
            self.roll_dir
        } else {
            Vec3::ZERO
        }
    }

    fn transition(&mut self, to: LocoState, events: &mut Vec<LocoEvent>) {
        if self.state != to {
            events.push(LocoEvent::StateChanged {
                from: self.state,
                to,
            });
            self.state = to;
        }
    }

    pub fn tick(&mut self, dt: f32, input: LocoInput) -> Vec<LocoEvent> {
        let mut events = Vec::new();
        if dt <= 0.0 {
            return events;
        }

        // Rolling runs to completion; input cannot cancel it.
        if self.state == LocoState::Rolling {
            self.roll_time += dt;
            if self.roll_time >= self.config.roll_duration {
                events.push(LocoEvent::RollEnded);
                let next = if input.want_crouch {
                    LocoState::Crouching
                } else {
                    LocoState::Standing
                };
                self.transition(next, &mut events);
            }
            self.regen(dt, &mut events);
            return events;
        }

        // Roll launch: needs stamina and a direction.
        if input.roll_pressed
            && input.moving
            && input.move_dir.length() > f32::EPSILON
            && self.stamina >= self.config.roll_stamina_cost
        {
            self.stamina -= self.config.roll_stamina_cost;
            self.roll_dir = Vec3::new(input.move_dir.x, 0.0, input.move_dir.z).normalized();
            self.roll_time = 0.0;
            events.push(LocoEvent::RollStarted);
            self.transition(LocoState::Rolling, &mut events);
            return events;
        }

        let can_sprint = input.moving && input.want_sprint && !self.exhausted && self.stamina > 0.0;
        let next = if input.want_crouch {
            if can_sprint {
                LocoState::CrouchSprinting
            } else {
                LocoState::Crouching
            }
        } else if can_sprint {
            LocoState::Sprinting
        } else {
            LocoState::Standing
        };
        self.transition(next, &mut events);

        // Stamina economy.
        match self.state {
            LocoState::Sprinting => self.drain(self.config.sprint_drain * dt, &mut events),
            LocoState::CrouchSprinting => {
                self.drain(self.config.crouch_sprint_drain * dt, &mut events)
            }
            _ => self.regen(dt, &mut events),
        }
        events
    }

    fn drain(&mut self, amount: f32, events: &mut Vec<LocoEvent>) {
        self.stamina -= amount;
        if self.stamina <= 0.0 {
            self.stamina = 0.0;
            if !self.exhausted {
                self.exhausted = true;
                events.push(LocoEvent::Exhausted);
            }
        }
    }

    fn regen(&mut self, dt: f32, events: &mut Vec<LocoEvent>) {
        self.stamina = (self.stamina + self.config.stamina_regen * dt).min(self.config.max_stamina);
        if self.exhausted && self.stamina >= self.config.exhausted_recover_at {
            self.exhausted = false;
            events.push(LocoEvent::Recovered);
        }
    }
}
