//! Stamina pool shared by wall-run, glide and dash. Drain is
//! immediate; regeneration waits out a short delay after the last
//! spend so feathering a move does not refill mid-air.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stamina {
    pub max: f32,
    pub current: f32,
    /// Points per second once regeneration starts.
    pub regen_per_sec: f32,
    /// Seconds after the last drain before regen begins.
    pub regen_delay: f32,
    since_drain: f32,
}

impl Stamina {
    pub fn new(max: f32, regen_per_sec: f32, regen_delay: f32) -> Self {
        Stamina {
            max: max.max(0.0),
            current: max.max(0.0),
            regen_per_sec: regen_per_sec.max(0.0),
            regen_delay: regen_delay.max(0.0),
            since_drain: f32::INFINITY,
        }
    }

    pub fn fraction(&self) -> f32 {
        if self.max <= 0.0 {
            0.0
        } else {
            (self.current / self.max).clamp(0.0, 1.0)
        }
    }

    pub fn is_exhausted(&self) -> bool {
        self.current <= 0.0
    }

    /// Spend up to `amount`; returns how much was actually spent
    /// (less than requested when the pool runs dry).
    pub fn drain(&mut self, amount: f32) -> f32 {
        let spent = amount.max(0.0).min(self.current);
        self.current -= spent;
        if spent > 0.0 {
            self.since_drain = 0.0;
        }
        spent
    }

    /// Try to spend a flat cost (dash). Fails without spending when
    /// the pool cannot cover it.
    pub fn try_spend(&mut self, amount: f32) -> bool {
        if self.current < amount {
            return false;
        }
        self.drain(amount);
        true
    }

    /// Advance regen. `can_regen` is the caller's gate (usually
    /// grounded or water-skimming, not mid wall-run).
    pub fn tick(&mut self, dt: f32, can_regen: bool) {
        if dt <= 0.0 {
            return;
        }
        self.since_drain += dt;
        if can_regen && self.since_drain >= self.regen_delay {
            self.current = (self.current + self.regen_per_sec * dt).min(self.max);
        }
    }
}
