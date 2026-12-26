//! Abstract background simulation: distant agents tick cheaply
//! (needs + routine only, at a coarse interval); agents near the
//! player are *promoted* to full entities, and demoted again when
//! far. Hysteresis prevents promote/demote flapping at the radius.

use crate::rng::Rng;
use crate::schedule::{Activity, Routine};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fidelity {
    Abstract,
    Full,
}

#[derive(Clone, Debug)]
pub struct Agent {
    pub id: u32,
    pub pos: [f32; 3],
    pub routine: Routine,
    pub activity: Activity,
    pub fidelity: Fidelity,
    /// Needs in [0,1]: 1 = fully satisfied.
    pub hunger: f32,
    pub energy: f32,
    pub social: f32,
    pub alive: bool,
    rng: Rng,
}

impl Agent {
    pub fn new(id: u32, pos: [f32; 3], routine: Routine, seed: u64) -> Self {
        Self {
            id,
            pos,
            routine,
            activity: Activity::Idle,
            fidelity: Fidelity::Abstract,
            hunger: 0.8,
            energy: 0.9,
            social: 0.6,
            alive: true,
            rng: Rng::new(seed ^ (id as u64).wrapping_mul(0x9E37_79B9)),
        }
    }

    /// Cheap tick: needs drift by activity, routine decides the
    /// activity, tiny deterministic wander inside the home area.
    pub fn tick_abstract(&mut self, minute_of_day: f32, dt_minutes: f32) {
        if !self.alive {
            return;
        }
        self.activity = self.routine.activity_at(minute_of_day);
        let h = dt_minutes / 60.0;
        match self.activity {
            Activity::Sleep => {
                self.energy = (self.energy + 0.14 * h).min(1.0);
                self.hunger = (self.hunger - 0.02 * h).max(0.0);
            }
            Activity::Eat => {
                self.hunger = (self.hunger + 0.6 * h).min(1.0);
            }
            Activity::Socialise => {
                self.social = (self.social + 0.3 * h).min(1.0);
                self.energy = (self.energy - 0.03 * h).max(0.0);
            }
            Activity::Work | Activity::Patrol | Activity::Travel => {
                self.energy = (self.energy - 0.07 * h).max(0.0);
                self.hunger = (self.hunger - 0.06 * h).max(0.0);
                self.social = (self.social - 0.02 * h).max(0.0);
            }
            _ => {
                self.hunger = (self.hunger - 0.03 * h).max(0.0);
                self.social = (self.social - 0.03 * h).max(0.0);
            }
        }
        // Deterministic wander, only while awake and mobile.
        if matches!(self.activity, Activity::Patrol | Activity::Travel | Activity::Idle) {
            let step = (dt_minutes * 0.5).min(5.0);
            self.pos[0] += self.rng.range_f32(-step, step);
            self.pos[2] += self.rng.range_f32(-step, step);
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SimSettings {
    /// Promote to Full inside this radius of the player.
    pub promote_radius: f32,
    /// Demote beyond this radius (must exceed promote for hysteresis).
    pub demote_radius: f32,
    /// Abstract tick interval in game minutes.
    pub abstract_interval_minutes: f32,
}

impl Default for SimSettings {
    fn default() -> Self {
        Self { promote_radius: 80.0, demote_radius: 120.0, abstract_interval_minutes: 5.0 }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SimEvents {
    pub promoted: usize,
    pub demoted: usize,
    pub abstract_ticked: usize,
}

pub struct Ecosystem {
    pub agents: Vec<Agent>,
    pub settings: SimSettings,
    accumulator: f32,
}

impl Ecosystem {
    pub fn new(settings: SimSettings) -> Self {
        Self { agents: Vec::new(), settings, accumulator: 0.0 }
    }

    pub fn add(&mut self, agent: Agent) {
        self.agents.push(agent);
    }

    pub fn full_count(&self) -> usize {
        self.agents.iter().filter(|a| a.fidelity == Fidelity::Full).count()
    }

    /// Advance by `dt_minutes` of game time. Promotion/demotion is
    /// evaluated every call; abstract needs tick on the coarse
    /// interval. Full agents are left to the caller's entity system
    /// (their needs still tick so demotion keeps continuity).
    pub fn tick(&mut self, player_pos: [f32; 3], minute_of_day: f32, dt_minutes: f32) -> SimEvents {
        let mut ev = SimEvents::default();
        let promote2 = self.settings.promote_radius.powi(2);
        let demote2 = self.settings.demote_radius.max(self.settings.promote_radius).powi(2);
        for a in &mut self.agents {
            if !a.alive {
                continue;
            }
            let dx = a.pos[0] - player_pos[0];
            let dz = a.pos[2] - player_pos[2];
            let d2 = dx * dx + dz * dz;
            match a.fidelity {
                Fidelity::Abstract if d2 <= promote2 => {
                    a.fidelity = Fidelity::Full;
                    ev.promoted += 1;
                }
                Fidelity::Full if d2 > demote2 => {
                    a.fidelity = Fidelity::Abstract;
                    ev.demoted += 1;
                }
                _ => {}
            }
        }
        self.accumulator += dt_minutes;
        while self.accumulator >= self.settings.abstract_interval_minutes {
            self.accumulator -= self.settings.abstract_interval_minutes;
            let step = self.settings.abstract_interval_minutes;
            for a in &mut self.agents {
                a.tick_abstract(minute_of_day, step);
                ev.abstract_ticked += 1;
            }
        }
        ev
    }
}
