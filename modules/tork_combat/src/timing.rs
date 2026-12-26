//! Combat time control: hit-stop (the brief freeze on impact)
//! and micro time-dilation (near-miss / perfect-parry slow-mo).
//! Both are timed effects on a single time scale; hit-stop wins
//! over dilation while active, and the scale eases back to 1.0
//! instead of snapping, which reads far better in motion.
//!
//! The caller multiplies its simulation dt by `scale()` each
//! frame. This layer owns no clock of its own: `tick` is fed
//! real (unscaled) dt.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimeControl {
    /// Scale during hit-stop (near zero, not exactly zero so
    /// particles/UI tied to sim time do not hard-freeze).
    pub hit_stop_scale: f32,
    hit_stop_left: f32,
    dilation_scale: f32,
    dilation_left: f32,
    /// Current eased scale, chasing the target.
    current: f32,
    /// How fast the scale recovers toward the target (per second,
    /// exponential approach rate).
    pub recovery_rate: f32,
}

impl Default for TimeControl {
    fn default() -> Self {
        TimeControl {
            hit_stop_scale: 0.05,
            hit_stop_left: 0.0,
            dilation_scale: 1.0,
            dilation_left: 0.0,
            current: 1.0,
            recovery_rate: 14.0,
        }
    }
}

impl TimeControl {
    pub fn new() -> Self {
        TimeControl::default()
    }

    /// Trigger hit-stop for `duration` real seconds. A longer
    /// remaining freeze is never shortened by a weaker hit.
    pub fn hit_stop(&mut self, duration: f32) {
        self.hit_stop_left = self.hit_stop_left.max(duration.max(0.0));
    }

    /// Trigger micro-dilation at `scale` (e.g. 0.35) for
    /// `duration` real seconds. A stronger (slower) active
    /// dilation is not overridden by a weaker one.
    pub fn dilate(&mut self, scale: f32, duration: f32) {
        let scale = scale.clamp(0.01, 1.0);
        if self.dilation_left <= 0.0 || scale <= self.dilation_scale {
            self.dilation_scale = scale;
            self.dilation_left = self.dilation_left.max(duration.max(0.0));
        }
    }

    pub fn in_hit_stop(&self) -> bool {
        self.hit_stop_left > 0.0
    }

    pub fn in_dilation(&self) -> bool {
        self.dilation_left > 0.0
    }

    fn target_scale(&self) -> f32 {
        if self.hit_stop_left > 0.0 {
            self.hit_stop_scale
        } else if self.dilation_left > 0.0 {
            self.dilation_scale
        } else {
            1.0
        }
    }

    /// Advance with real dt; returns the eased time scale to
    /// apply to simulation dt this frame.
    pub fn tick(&mut self, real_dt: f32) -> f32 {
        if real_dt > 0.0 {
            self.hit_stop_left = (self.hit_stop_left - real_dt).max(0.0);
            self.dilation_left = (self.dilation_left - real_dt).max(0.0);
            let target = self.target_scale();
            // Snap down fast (impact must feel instant), ease back
            // up at recovery_rate.
            if target < self.current {
                self.current = target;
            } else {
                let blend = 1.0 - (-self.recovery_rate * real_dt).exp();
                self.current += (target - self.current) * blend;
                if (self.current - target).abs() < 0.001 {
                    self.current = target;
                }
            }
        }
        self.current
    }

    pub fn scale(&self) -> f32 {
        self.current
    }
}
