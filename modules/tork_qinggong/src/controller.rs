//! Qinggong traversal state machine. The caller (character body
//! on the default Jolt physics) supplies sensed facts each step —
//! grounded, wall proximity, water surface contact — and this
//! layer decides the traversal state, adjusts velocity, spends
//! stamina/dash charges, and emits events (ripples, sinks, dash
//! use) for animation/audio/VFX. It does no collision queries of
//! its own.

use crate::stamina::Stamina;
use crate::vec3::Vec3;
use crate::zones::{gravity_scale_at, GravityZone};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WallSide {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TraversalState {
    Grounded,
    Airborne,
    WallRun(WallSide),
    WaterSkim,
    Glide,
    Dash,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    WallRunStarted(WallSide),
    WallRunEnded,
    /// Foot touched water while skimming: spawn a ripple ring here.
    Ripple,
    WaterSkimStarted,
    /// Speed fell below the skim threshold: the character sinks.
    Sank,
    DashUsed { charges_left: u32 },
    DashDenied,
    GlideStarted,
    GlideEnded,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QinggongConfig {
    pub gravity: f32,
    /// Minimum horizontal speed to start/keep a wall-run (m/s).
    pub wall_run_min_speed: f32,
    /// Gravity scale while wall-running (0 = runs level).
    pub wall_run_gravity_scale: f32,
    pub wall_run_stamina_per_sec: f32,
    /// Minimum horizontal speed to skim on water (m/s). Below it,
    /// the character sinks.
    pub skim_min_speed: f32,
    /// Seconds between ripple events while skimming.
    pub ripple_interval: f32,
    pub dash_charges_max: u32,
    pub dash_speed: f32,
    pub dash_duration: f32,
    pub dash_stamina_cost: f32,
    /// Fastest allowed fall while gliding (m/s, positive number).
    pub glide_max_fall_speed: f32,
    pub glide_stamina_per_sec: f32,
}

impl Default for QinggongConfig {
    fn default() -> Self {
        QinggongConfig {
            gravity: -22.0,
            wall_run_min_speed: 6.0,
            wall_run_gravity_scale: 0.25,
            wall_run_stamina_per_sec: 18.0,
            skim_min_speed: 7.0,
            ripple_interval: 0.22,
            dash_charges_max: 2,
            dash_speed: 18.0,
            dash_duration: 0.18,
            dash_stamina_cost: 12.0,
            glide_max_fall_speed: 2.5,
            glide_stamina_per_sec: 8.0,
        }
    }
}

/// Sensed facts + intent for one step, supplied by the caller.
#[derive(Debug, Clone, Copy, Default)]
pub struct StepInput {
    pub position: Vec3,
    pub grounded: bool,
    /// Wall within reach on this side, if any (caller raycasts).
    pub wall: Option<WallSide>,
    /// Feet are at a water surface this step.
    pub on_water: bool,
    pub want_dash: bool,
    /// Dash direction (usually facing/move direction).
    pub dash_direction: Vec3,
    pub want_glide: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StepOutput {
    pub state: TraversalState,
    pub velocity: Vec3,
    /// Gravity scale actually applied this step (zone x state).
    pub gravity_scale: f32,
    pub events: Vec<Event>,
}

#[derive(Debug, Clone)]
pub struct Qinggong {
    pub config: QinggongConfig,
    pub stamina: Stamina,
    state: TraversalState,
    velocity: Vec3,
    dash_charges: u32,
    dash_time_left: f32,
    ripple_timer: f32,
    was_on_water: bool,
}

impl Qinggong {
    pub fn new(config: QinggongConfig, stamina: Stamina) -> Self {
        Qinggong {
            dash_charges: config.dash_charges_max,
            config,
            stamina,
            state: TraversalState::Grounded,
            velocity: Vec3::ZERO,
            dash_time_left: 0.0,
            ripple_timer: 0.0,
            was_on_water: false,
        }
    }

    pub fn state(&self) -> TraversalState {
        self.state
    }

    pub fn velocity(&self) -> Vec3 {
        self.velocity
    }

    pub fn dash_charges(&self) -> u32 {
        self.dash_charges
    }

    /// Caller sets velocity from the character body (jump impulse,
    /// knockback, landing...) before stepping.
    pub fn set_velocity(&mut self, velocity: Vec3) {
        self.velocity = velocity;
    }

    pub fn step(&mut self, dt: f32, input: StepInput, zones: &[GravityZone]) -> StepOutput {
        let cfg = self.config;
        let mut events = Vec::new();
        if dt <= 0.0 {
            return StepOutput {
                state: self.state,
                velocity: self.velocity,
                gravity_scale: 1.0,
                events,
            };
        }

        let zone_scale = gravity_scale_at(zones, input.position);
        let horizontal_speed = self.velocity.horizontal_length();
        let was = self.state;

        // --- Dash trigger (highest priority intent) ---
        if input.want_dash && self.state != TraversalState::Dash {
            if self.dash_charges > 0 && self.stamina.try_spend(cfg.dash_stamina_cost) {
                self.dash_charges -= 1;
                let dir = input.dash_direction.normalized();
                let dir = if dir == Vec3::ZERO {
                    self.velocity.horizontal_normalized()
                } else {
                    dir
                };
                self.velocity = dir * cfg.dash_speed;
                self.dash_time_left = cfg.dash_duration;
                self.state = TraversalState::Dash;
                events.push(Event::DashUsed { charges_left: self.dash_charges });
            } else {
                events.push(Event::DashDenied);
            }
        }

        // --- State resolution ---
        if self.state == TraversalState::Dash {
            self.dash_time_left -= dt;
            if self.dash_time_left <= 0.0 {
                self.state = if input.grounded {
                    TraversalState::Grounded
                } else {
                    TraversalState::Airborne
                };
            }
        } else if input.grounded {
            self.state = TraversalState::Grounded;
        } else if input.on_water {
            if horizontal_speed >= cfg.skim_min_speed {
                if was != TraversalState::WaterSkim {
                    events.push(Event::WaterSkimStarted);
                    events.push(Event::Ripple);
                    self.ripple_timer = cfg.ripple_interval;
                }
                self.state = TraversalState::WaterSkim;
            } else {
                if !self.was_on_water || was == TraversalState::WaterSkim {
                    events.push(Event::Sank);
                }
                self.state = TraversalState::Airborne;
            }
        } else if let Some(side) = input.wall {
            if horizontal_speed >= cfg.wall_run_min_speed && !self.stamina.is_exhausted() {
                if was != TraversalState::WallRun(side) {
                    events.push(Event::WallRunStarted(side));
                }
                self.state = TraversalState::WallRun(side);
            } else {
                self.state = TraversalState::Airborne;
            }
        } else if input.want_glide && self.velocity.y < 0.0 && !self.stamina.is_exhausted() {
            if was != TraversalState::Glide {
                events.push(Event::GlideStarted);
            }
            self.state = TraversalState::Glide;
        } else {
            self.state = TraversalState::Airborne;
        }

        if matches!(was, TraversalState::WallRun(_))
            && !matches!(self.state, TraversalState::WallRun(_))
        {
            events.push(Event::WallRunEnded);
        }
        if was == TraversalState::Glide && self.state != TraversalState::Glide {
            events.push(Event::GlideEnded);
        }

        // --- Per-state physics shaping ---
        let mut gravity_scale = zone_scale;
        match self.state {
            TraversalState::Grounded => {
                if self.velocity.y < 0.0 {
                    self.velocity.y = 0.0;
                }
                self.dash_charges = cfg.dash_charges_max;
            }
            TraversalState::Dash => {
                // Gravity suspended for the dash burst.
                gravity_scale = 0.0;
            }
            TraversalState::WallRun(_) => {
                gravity_scale = zone_scale * cfg.wall_run_gravity_scale;
                self.stamina.drain(cfg.wall_run_stamina_per_sec * dt);
                if self.stamina.is_exhausted() {
                    self.state = TraversalState::Airborne;
                    events.push(Event::WallRunEnded);
                }
            }
            TraversalState::WaterSkim => {
                // Feet stay on the surface; no gravity sink while
                // fast enough. Ripples tick for VFX/audio.
                gravity_scale = 0.0;
                if self.velocity.y < 0.0 {
                    self.velocity.y = 0.0;
                }
                self.ripple_timer -= dt;
                if self.ripple_timer <= 0.0 {
                    events.push(Event::Ripple);
                    self.ripple_timer = cfg.ripple_interval;
                }
            }
            TraversalState::Glide => {
                self.stamina.drain(cfg.glide_stamina_per_sec * dt);
                let floor = -cfg.glide_max_fall_speed;
                if self.velocity.y < floor {
                    self.velocity.y = floor;
                }
                if self.stamina.is_exhausted() {
                    self.state = TraversalState::Airborne;
                    events.push(Event::GlideEnded);
                }
            }
            TraversalState::Airborne => {}
        }

        // Gravity integration (skipped where scale is 0).
        self.velocity.y += cfg.gravity * gravity_scale * dt;
        if self.state == TraversalState::Glide {
            let floor = -cfg.glide_max_fall_speed;
            if self.velocity.y < floor {
                self.velocity.y = floor;
            }
        }

        self.was_on_water = input.on_water;
        let can_regen = matches!(
            self.state,
            TraversalState::Grounded | TraversalState::WaterSkim
        );
        self.stamina.tick(dt, can_regen);

        StepOutput {
            state: self.state,
            velocity: self.velocity,
            gravity_scale,
            events,
        }
    }
}
