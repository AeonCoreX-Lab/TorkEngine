//! Animation <-> physics blend weight driven by impact.
//! Weight 1 = fully animation-driven (muscles at full strength),
//! 0 = full ragdoll. Hits knock the weight down by impact
//! magnitude (smoothstep); it recovers over time at a rate the
//! balance state modulates.

#[derive(Clone, Copy, Debug)]
pub struct BlendState {
    /// Current animation weight 0..1.
    pub weight: f32,
    /// Impact (angular impulse magnitude) that fully ragdolls.
    pub full_ragdoll_impulse: f32,
    /// Weight recovery per second when balanced.
    pub recovery_rate: f32,
    /// Seconds since the last significant hit.
    pub time_since_hit_s: f32,
}

impl Default for BlendState {
    fn default() -> Self {
        BlendState {
            weight: 1.0,
            full_ragdoll_impulse: 14.0,
            recovery_rate: 0.55,
            time_since_hit_s: f32::INFINITY,
        }
    }
}

impl BlendState {
    pub fn new() -> Self {
        BlendState::default()
    }

    /// Register a hit of the given impulse magnitude. Small taps
    /// barely disturb the pose; big hits fully ragdoll.
    pub fn on_hit(&mut self, impulse_magnitude: f32) {
        let t = (impulse_magnitude / self.full_ragdoll_impulse.max(0.01)).clamp(0.0, 1.0);
        let smooth = t * t * (3.0 - 2.0 * t);
        self.weight = (self.weight - smooth).clamp(0.0, 1.0);
        if impulse_magnitude > 0.5 {
            self.time_since_hit_s = 0.0;
        }
    }

    /// Recover toward animation. `balance_factor` 0..1 scales the
    /// rate (fallen/airborne recover slowly or not at all).
    /// A short grace period after a hit prevents instant snap-back.
    pub fn tick(&mut self, dt: f32, balance_factor: f32) {
        self.time_since_hit_s += dt;
        if self.time_since_hit_s < 0.25 {
            return;
        }
        let rate = self.recovery_rate * balance_factor.clamp(0.0, 1.0);
        self.weight = (self.weight + rate * dt).clamp(0.0, 1.0);
    }

    /// Force full ragdoll (death, knockout).
    pub fn go_limp(&mut self) {
        self.weight = 0.0;
        self.time_since_hit_s = 0.0;
    }
}
