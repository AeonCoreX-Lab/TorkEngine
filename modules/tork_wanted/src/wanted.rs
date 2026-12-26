//! Wanted level: heat accumulation, escalation, decay.

/// Heat thresholds for levels 1..=5.
pub const LEVEL_THRESHOLDS: [f32; 5] = [10.0, 30.0, 60.0, 110.0, 180.0];

#[derive(Clone, Copy, Debug)]
pub struct WantedState {
    heat: f32,
    last_seen_at: f64,
    /// Seconds unseen before heat starts decaying.
    pub decay_grace_s: f64,
    /// Heat lost per second while decaying.
    pub decay_rate: f32,
}

impl Default for WantedState {
    fn default() -> Self {
        WantedState::new()
    }
}

impl WantedState {
    pub fn new() -> WantedState {
        WantedState {
            heat: 0.0,
            last_seen_at: f64::NEG_INFINITY,
            decay_grace_s: 10.0,
            decay_rate: 3.0,
        }
    }

    pub fn heat(&self) -> f32 {
        self.heat
    }

    /// Wanted level 0..=5 from current heat.
    pub fn level(&self) -> u8 {
        LEVEL_THRESHOLDS.iter().filter(|&&t| self.heat >= t).count() as u8
    }

    /// Add heat from a witnessed/reported offence. Also counts as
    /// the suspect being seen now.
    pub fn add_heat(&mut self, amount: f32, now: f64) {
        self.heat = (self.heat + amount.max(0.0)).max(0.0);
        self.last_seen_at = now;
    }

    /// Advance time. While `seen`, the decay clock resets. Once
    /// unseen for longer than the grace period, heat decays.
    pub fn tick(&mut self, now: f64, dt: f32, seen: bool) {
        if seen {
            self.last_seen_at = now;
            return;
        }
        if now - self.last_seen_at > self.decay_grace_s && dt > 0.0 {
            self.heat = (self.heat - self.decay_rate * dt).max(0.0);
        }
    }

    /// Pursuit units dispatched at a level (planning numbers).
    pub fn pursuit_units(level: u8) -> u32 {
        match level {
            0 => 0,
            1 => 1,
            2 => 2,
            3 => 4,
            4 => 6,
            _ => 9,
        }
    }

    /// Pursuit aggression 0..1 at a level (ramming, roadblocks...).
    pub fn aggression(level: u8) -> f32 {
        (level as f32 / 5.0).clamp(0.0, 1.0)
    }
}
