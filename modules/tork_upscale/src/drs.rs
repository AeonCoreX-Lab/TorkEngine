//! Dynamic resolution controller: adapts the render scale to hold
//! a frame-time budget.
//!
//! Design points, all deliberate:
//! - Frame times are smoothed with an EMA; single spikes (asset
//!   loads, shader compiles) must not resize the render target.
//! - A hysteresis band around the budget stops oscillation: inside
//!   `budget * (1 ± hysteresis)` nothing changes.
//! - Pixel count grows with scale squared, so the correction is
//!   `scale * sqrt(budget / frame_time)`, clamped to a maximum step
//!   per adjustment so quality changes stay gradual.
//! - After each adjustment a cooldown of N frames lets the new
//!   scale's frame time actually show up in the EMA before the next
//!   decision.
//! - Scale is hard-clamped to `[min_scale, max_scale]`; the quality
//!   mode picks the starting point, DRS moves within the bounds.

/// Controller tuning. `Default` targets 60 fps between Ultra
/// Performance and native resolution.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrsConfig {
    /// Frame-time budget in milliseconds (16.67 for 60 fps).
    pub target_frame_ms: f32,
    /// Lowest render scale DRS may reach, in `(0, 1]`.
    pub min_scale: f32,
    /// Highest render scale DRS may reach, in `(0, 1]`.
    pub max_scale: f32,
    /// Dead band as a fraction of the budget, e.g. 0.05 = ±5%.
    pub hysteresis: f32,
    /// Largest scale change per adjustment, e.g. 0.05.
    pub max_step: f32,
    /// Frames to wait after an adjustment before adjusting again.
    pub cooldown_frames: u32,
    /// EMA weight of each new frame-time sample, in `(0, 1]`.
    pub ema_alpha: f32,
}

impl Default for DrsConfig {
    fn default() -> Self {
        DrsConfig {
            target_frame_ms: 1000.0 / 60.0,
            min_scale: 1.0 / 3.0,
            max_scale: 1.0,
            hysteresis: 0.05,
            max_step: 0.05,
            cooldown_frames: 30,
            ema_alpha: 0.1,
        }
    }
}

/// Why a `DrsConfig` was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrsConfigError {
    BadTargetFrameMs,
    BadScaleBounds,
    BadHysteresis,
    BadMaxStep,
    BadEmaAlpha,
}

impl DrsConfig {
    pub fn validate(&self) -> Result<(), DrsConfigError> {
        if !self.target_frame_ms.is_finite() || self.target_frame_ms <= 0.0 {
            return Err(DrsConfigError::BadTargetFrameMs);
        }
        if !(self.min_scale.is_finite()
            && self.max_scale.is_finite()
            && self.min_scale > 0.0
            && self.min_scale <= self.max_scale
            && self.max_scale <= 1.0)
        {
            return Err(DrsConfigError::BadScaleBounds);
        }
        if !self.hysteresis.is_finite() || !(0.0..0.5).contains(&self.hysteresis) {
            return Err(DrsConfigError::BadHysteresis);
        }
        if !self.max_step.is_finite() || self.max_step <= 0.0 || self.max_step > 1.0 {
            return Err(DrsConfigError::BadMaxStep);
        }
        if !self.ema_alpha.is_finite() || self.ema_alpha <= 0.0 || self.ema_alpha > 1.0 {
            return Err(DrsConfigError::BadEmaAlpha);
        }
        Ok(())
    }
}

/// Result of one `update` call.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrsDecision {
    /// Render scale to use from the next frame.
    pub scale: f32,
    /// True only when the scale actually changed this frame; the
    /// caller resizes the render target and resets temporal
    /// history exactly then, not every frame.
    pub changed: bool,
}

/// Stateful controller; one per viewport.
#[derive(Debug, Clone)]
pub struct DynamicResolution {
    config: DrsConfig,
    scale: f32,
    ema_frame_ms: Option<f32>,
    cooldown: u32,
    rejected_samples: u64,
    adjustments: u64,
}

impl DynamicResolution {
    /// `initial_scale` is clamped into the configured bounds.
    pub fn new(config: DrsConfig, initial_scale: f32) -> Result<Self, DrsConfigError> {
        config.validate()?;
        let scale = if initial_scale.is_finite() {
            initial_scale.clamp(config.min_scale, config.max_scale)
        } else {
            config.max_scale
        };
        Ok(DynamicResolution {
            config,
            scale,
            ema_frame_ms: None,
            cooldown: 0,
            rejected_samples: 0,
            adjustments: 0,
        })
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    pub fn config(&self) -> DrsConfig {
        self.config
    }

    /// Smoothed frame time, once at least one valid sample arrived.
    pub fn ema_frame_ms(&self) -> Option<f32> {
        self.ema_frame_ms
    }

    /// Non-finite / non-positive samples ignored so far. A rising
    /// count means the caller's timer is broken, not that DRS is.
    pub fn rejected_samples(&self) -> u64 {
        self.rejected_samples
    }

    pub fn adjustments(&self) -> u64 {
        self.adjustments
    }

    /// Jump straight to a scale (quality-mode switch, user setting),
    /// clamped to bounds, and restart the cooldown so DRS does not
    /// immediately fight the explicit choice.
    pub fn set_scale(&mut self, scale: f32) {
        if scale.is_finite() {
            self.scale = scale.clamp(self.config.min_scale, self.config.max_scale);
            self.cooldown = self.config.cooldown_frames;
        }
    }

    /// Feed one frame's GPU+CPU frame time in milliseconds.
    pub fn update(&mut self, frame_ms: f32) -> DrsDecision {
        if !frame_ms.is_finite() || frame_ms <= 0.0 {
            self.rejected_samples += 1;
            return DrsDecision {
                scale: self.scale,
                changed: false,
            };
        }
        let alpha = self.config.ema_alpha;
        let ema = match self.ema_frame_ms {
            Some(prev) => prev + alpha * (frame_ms - prev),
            None => frame_ms,
        };
        self.ema_frame_ms = Some(ema);

        if self.cooldown > 0 {
            self.cooldown -= 1;
            return DrsDecision {
                scale: self.scale,
                changed: false,
            };
        }

        let budget = self.config.target_frame_ms;
        let over = ema > budget * (1.0 + self.config.hysteresis);
        let under = ema < budget * (1.0 - self.config.hysteresis);
        if !over && !under {
            return DrsDecision {
                scale: self.scale,
                changed: false,
            };
        }

        // Pixel count ~ scale^2, hence the square root. Clamp the
        // step, then the bounds; at a bound the scale simply stays.
        let desired = self.scale * (budget / ema).sqrt();
        let stepped = self.scale
            + (desired - self.scale).clamp(-self.config.max_step, self.config.max_step);
        let new_scale = stepped.clamp(self.config.min_scale, self.config.max_scale);
        if (new_scale - self.scale).abs() < f32::EPSILON {
            return DrsDecision {
                scale: self.scale,
                changed: false,
            };
        }
        self.scale = new_scale;
        self.cooldown = self.config.cooldown_frames;
        self.adjustments += 1;
        DrsDecision {
            scale: self.scale,
            changed: true,
        }
    }
}
