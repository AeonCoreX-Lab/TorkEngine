//! Deterministic spray pattern and counter-strafe accuracy model.
//!
//! Competitive shooters make automatic fire *learnable*: a weapon's
//! recoil follows a fixed pattern (climb, then sway) that a practised
//! player pulls against, instead of pure random spread. Here the
//! pattern is generated deterministically from a seed — same seed,
//! same pattern, on client and server — so the server can validate
//! sprayed shots against exactly the offsets the client rendered.
//!
//! Accuracy while moving follows the counter-strafe model: spread
//! scales with movement speed, and tapping the opposite movement key
//! (counter-strafing) decelerates the player faster than friction
//! alone, reaching the accurate speed threshold sooner. Standing
//! still (or crouching) is accurate; running and jumping are not.
//!
//! Honest limits: this is a model with tunable constants, not a copy
//! of any game's weapon data. Pattern offsets are in degrees of
//! yaw/pitch added to the aim direction; converting to a view punch
//! or crosshair displacement is presentation, owned by the game.

/// Deterministic xorshift64* PRNG — tiny, seedable, identical on
/// every platform (integer arithmetic only).
#[derive(Clone, Copy, Debug)]
struct XorShift64Star {
    state: u64,
}

impl XorShift64Star {
    fn new(seed: u64) -> Self {
        // Zero is a fixed point for xorshift; remap it.
        XorShift64Star {
            state: if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed },
        }
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Uniform float in `[-1.0, 1.0)`.
    fn next_signed(&mut self) -> f32 {
        let bits = (self.next_u64() >> 40) as u32; // 24 bits
        (bits as f32 / (1u32 << 24) as f32) * 2.0 - 1.0
    }
}

/// One shot's recoil offset from the aim point, in degrees.
/// Positive pitch climbs up; positive yaw drifts right.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RecoilOffset {
    pub yaw_deg: f32,
    pub pitch_deg: f32,
}

/// A fixed, learnable spray pattern: `offsets[i]` is where shot `i`
/// (0-based) of a continuous burst lands relative to the aim point.
#[derive(Clone, Debug, PartialEq)]
pub struct SprayPattern {
    offsets: Vec<RecoilOffset>,
}

impl SprayPattern {
    /// Generate a pattern of `shots` offsets from `seed`.
    ///
    /// Shape: the first shots climb almost straight up with growing
    /// pitch, then the pattern sways side to side with increasing
    /// amplitude while pitch growth flattens — the classic learnable
    /// spray silhouette. Small seeded jitter (±0.05°) keeps two
    /// weapons with different seeds from feeling identical while
    /// staying deterministic per weapon.
    pub fn generate(seed: u64, shots: usize) -> Self {
        let mut rng = XorShift64Star::new(seed);
        let mut offsets = Vec::with_capacity(shots);
        let mut pitch = 0.0f32;
        for i in 0..shots {
            if i > 0 {
                // Climb per shot decays: fast early, flattening later.
                pitch += 0.55 / (1.0 + i as f32 * 0.12);
            }
            // Sway starts after the initial climb and grows.
            let sway_phase = (i as f32 - 4.0).max(0.0);
            let yaw = (sway_phase * 0.55).sin() * (0.15 + sway_phase * 0.06);
            offsets.push(RecoilOffset {
                yaw_deg: yaw + rng.next_signed() * 0.05,
                pitch_deg: pitch + rng.next_signed() * 0.05,
            });
        }
        // First shot is (near-)perfectly accurate by design.
        if let Some(first) = offsets.first_mut() {
            *first = RecoilOffset::default();
        }
        SprayPattern { offsets }
    }

    /// Build from explicit offsets (hand-authored weapon data).
    pub fn from_offsets(offsets: Vec<RecoilOffset>) -> Self {
        SprayPattern { offsets }
    }

    pub fn len(&self) -> usize {
        self.offsets.len()
    }

    pub fn is_empty(&self) -> bool {
        self.offsets.is_empty()
    }

    /// Offset for shot `index` of a burst. Bursts longer than the
    /// pattern hold the final offset (the pattern has fully bloomed).
    pub fn offset(&self, index: usize) -> RecoilOffset {
        if self.offsets.is_empty() {
            return RecoilOffset::default();
        }
        self.offsets[index.min(self.offsets.len() - 1)]
    }
}

/// Per-weapon burst state: tracks position in the pattern and
/// recovery between bursts.
#[derive(Clone, Debug)]
pub struct WeaponState {
    pattern: SprayPattern,
    shots_fired: usize,
    last_shot_us: Option<u64>,
    /// Pause after which the pattern fully resets.
    reset_after_us: u64,
    /// Pause after which the pattern decays by one shot per
    /// `decay_interval_us` (partial recovery for tapped fire).
    decay_interval_us: u64,
}

impl WeaponState {
    pub fn new(pattern: SprayPattern) -> Self {
        WeaponState {
            pattern,
            shots_fired: 0,
            last_shot_us: None,
            reset_after_us: 400_000,
            decay_interval_us: 100_000,
        }
    }

    pub fn shots_fired(&self) -> usize {
        self.shots_fired
    }

    /// Fire one shot at `now_us`; returns its recoil offset.
    pub fn fire(&mut self, now_us: u64) -> RecoilOffset {
        if let Some(last) = self.last_shot_us {
            let gap = now_us.saturating_sub(last);
            if gap >= self.reset_after_us {
                self.shots_fired = 0;
            } else if gap >= self.decay_interval_us {
                let decay = (gap / self.decay_interval_us) as usize;
                self.shots_fired = self.shots_fired.saturating_sub(decay);
            }
        }
        let offset = self.pattern.offset(self.shots_fired);
        self.shots_fired += 1;
        self.last_shot_us = Some(now_us);
        offset
    }

    /// Force-reset (weapon switch, round start).
    pub fn reset(&mut self) {
        self.shots_fired = 0;
        self.last_shot_us = None;
    }
}

/// Movement-accuracy tuning.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AccuracyModel {
    /// Spread (degrees, cone half-angle) standing still.
    pub base_spread_deg: f32,
    /// Additional spread at full run speed.
    pub move_spread_deg: f32,
    /// Additional spread while airborne.
    pub air_spread_deg: f32,
    /// Multiplier applied to total spread while crouched.
    pub crouch_factor: f32,
    /// Speed (m/s) at or below which the player counts as accurate
    /// (first-shot precision). Above it, spread scales up.
    pub accurate_speed: f32,
    /// Speed (m/s) at which movement spread maxes out.
    pub max_speed: f32,
}

impl Default for AccuracyModel {
    fn default() -> Self {
        AccuracyModel {
            base_spread_deg: 0.15,
            move_spread_deg: 2.5,
            air_spread_deg: 4.0,
            crouch_factor: 0.6,
            accurate_speed: 0.8,
            max_speed: 5.5,
        }
    }
}

impl AccuracyModel {
    /// Spread cone half-angle in degrees for the given movement state.
    pub fn spread_deg(&self, speed: f32, crouched: bool, airborne: bool) -> f32 {
        let speed = speed.abs();
        let move_t = if speed <= self.accurate_speed {
            0.0
        } else {
            ((speed - self.accurate_speed)
                / (self.max_speed - self.accurate_speed).max(0.01))
            .clamp(0.0, 1.0)
        };
        let mut spread = self.base_spread_deg + self.move_spread_deg * move_t;
        if airborne {
            spread += self.air_spread_deg;
        }
        if crouched && !airborne {
            spread *= self.crouch_factor;
        }
        spread
    }

    /// Is the player slow enough for first-shot accuracy?
    pub fn is_accurate(&self, speed: f32, airborne: bool) -> bool {
        !airborne && speed.abs() <= self.accurate_speed
    }
}

/// One-dimensional lateral movement with counter-strafe deceleration.
///
/// The game feeds movement input each tick (`-1`, `0`, `+1`); this
/// integrates velocity with ground friction, acceleration, and the
/// counter-strafe bonus: input *against* current velocity decelerates
/// at `counter_accel`, much faster than friction, so a player who
/// counter-strafes reaches accurate speed in a few ticks while a
/// player who just releases the key slides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrafeState {
    /// Signed lateral velocity, m/s.
    pub velocity: f32,
    pub max_speed: f32,
    /// Acceleration (m/s^2) when input is with / from rest.
    pub accel: f32,
    /// Deceleration (m/s^2) when input opposes velocity.
    pub counter_accel: f32,
    /// Friction deceleration (m/s^2) with no input.
    pub friction: f32,
}

impl Default for StrafeState {
    fn default() -> Self {
        StrafeState {
            velocity: 0.0,
            max_speed: 5.5,
            accel: 30.0,
            counter_accel: 90.0,
            friction: 18.0,
        }
    }
}

impl StrafeState {
    /// Advance one step. `input` is -1, 0 or +1 (clamped).
    /// Returns the new velocity.
    pub fn update(&mut self, input: i32, dt_seconds: f32) -> f32 {
        let input = input.clamp(-1, 1);
        let dt = dt_seconds.max(0.0);
        if input == 0 {
            // Friction slide towards zero, never past it.
            let decel = self.friction * dt;
            if self.velocity.abs() <= decel {
                self.velocity = 0.0;
            } else {
                self.velocity -= decel * self.velocity.signum();
            }
        } else {
            let dir = input as f32;
            let opposing = self.velocity != 0.0 && self.velocity.signum() != dir;
            let rate = if opposing {
                self.counter_accel
            } else {
                self.accel
            };
            self.velocity =
                (self.velocity + dir * rate * dt).clamp(-self.max_speed, self.max_speed);
        }
        self.velocity
    }

    pub fn speed(&self) -> f32 {
        self.velocity.abs()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pattern_is_deterministic_per_seed() {
        let a = SprayPattern::generate(42, 30);
        let b = SprayPattern::generate(42, 30);
        let c = SprayPattern::generate(43, 30);
        assert_eq!(a, b); // client and server agree exactly
        assert_ne!(a, c);
        assert_eq!(a.len(), 30);
    }

    #[test]
    fn pattern_climbs_then_sways_first_shot_accurate() {
        let p = SprayPattern::generate(7, 30);
        assert_eq!(p.offset(0), RecoilOffset::default());
        // Pitch climbs monotonically (jitter is smaller than climb).
        for i in 1..15 {
            assert!(
                p.offset(i).pitch_deg > p.offset(i - 1).pitch_deg - 0.1,
                "pitch should climb at shot {i}"
            );
        }
        assert!(p.offset(29).pitch_deg > 2.0);
        // Late pattern sways to both sides.
        let yaws: Vec<f32> = (10..30).map(|i| p.offset(i).yaw_deg).collect();
        assert!(yaws.iter().any(|&y| y > 0.2));
        assert!(yaws.iter().any(|&y| y < -0.2));
        // Beyond the pattern: holds final offset.
        assert_eq!(p.offset(10_000), p.offset(29));
    }

    #[test]
    fn weapon_state_burst_decay_and_reset() {
        let mut w = WeaponState::new(SprayPattern::generate(1, 30));
        let first = w.fire(0);
        assert_eq!(first, RecoilOffset::default());
        w.fire(90_000); // 90 ms later: no decay yet, burst continues
        assert_eq!(w.shots_fired(), 2);
        // A 250 ms pause decays two steps: back to an accurate shot.
        let tapped = w.fire(340_000);
        assert_eq!(tapped, RecoilOffset::default());
        // Rapid fire advances through the pattern.
        let mut w2 = WeaponState::new(SprayPattern::generate(1, 30));
        for i in 0..10u64 {
            w2.fire(i * 10_000);
        }
        assert_eq!(w2.shots_fired(), 10);
        // Long pause fully resets: next shot is accurate again.
        let after_pause = w2.fire(10_000_000);
        assert_eq!(after_pause, RecoilOffset::default());
        assert_eq!(w2.shots_fired(), 1);
    }

    #[test]
    fn accuracy_standing_crouch_run_air() {
        let m = AccuracyModel::default();
        let standing = m.spread_deg(0.0, false, false);
        let crouched = m.spread_deg(0.0, true, false);
        let running = m.spread_deg(5.5, false, false);
        let airborne = m.spread_deg(5.5, false, true);
        assert!(crouched < standing);
        assert!(standing < running);
        assert!(running < airborne);
        assert!(m.is_accurate(0.5, false));
        assert!(!m.is_accurate(3.0, false));
        assert!(!m.is_accurate(0.0, true)); // jumping is never accurate
        // Spread is monotonic in speed.
        let mut prev = 0.0;
        for i in 0..=11 {
            let s = m.spread_deg(i as f32 * 0.5, false, false);
            assert!(s >= prev);
            prev = s;
        }
    }

    #[test]
    fn counter_strafe_stops_faster_than_friction() {
        let dt = 1.0 / 128.0;
        let model = AccuracyModel::default();

        // Player running right at full speed, then counter-strafes.
        let mut counter = StrafeState {
            velocity: 5.5,
            ..StrafeState::default()
        };
        let mut counter_ticks = 0;
        while !model.is_accurate(counter.speed(), false) && counter_ticks < 128 {
            counter.update(-1, dt);
            counter_ticks += 1;
        }

        // Same player just releasing the key (friction only).
        let mut slide = StrafeState {
            velocity: 5.5,
            ..StrafeState::default()
        };
        let mut slide_ticks = 0;
        while !model.is_accurate(slide.speed(), false) && slide_ticks < 128 {
            slide.update(0, dt);
            slide_ticks += 1;
        }

        assert!(counter_ticks < slide_ticks);
        assert!(counter_ticks <= 10, "counter-strafe took {counter_ticks} ticks");
        // Holding the counter key then accelerates the other way,
        // capped at max speed.
        for _ in 0..128 {
            counter.update(-1, dt);
        }
        assert_eq!(counter.velocity, -5.5);
        // Friction stops exactly at zero, no oscillation.
        for _ in 0..128 {
            slide.update(0, dt);
        }
        assert_eq!(slide.velocity, 0.0);
    }
}
