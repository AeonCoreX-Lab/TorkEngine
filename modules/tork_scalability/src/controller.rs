//! Runtime FPS-driven tier controller.
//!
//! Frame times are EMA-smoothed and compared against a budget
//! (default 16.67 ms / 60 FPS). The rules are asymmetric on
//! purpose, matching how quality scaling should feel:
//!
//! - **Downgrade fast**: `downgrade_frames` consecutive over-budget
//!   frames step the tier down — a struggling machine gets relief
//!   within a second.
//! - **Upgrade slow**: `upgrade_frames` (much larger) consecutive
//!   frames with real headroom (below `headroom_ratio` of budget)
//!   step back up — brief easy scenes do not bounce quality.
//! - **Cooldown** after every change: no further change for
//!   `cooldown_frames`, so the effect of a change is measured
//!   before the next one.
//! - Tier bounds (`min_tier`/`max_tier`) are hard: a user who
//!   pinned Ultra gets Ultra, and the controller reports nothing.

use crate::tier::QualityTier;

/// Controller tuning.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ControllerConfig {
    /// Frame-time budget in milliseconds.
    pub budget_ms: f32,
    /// EMA smoothing factor in `(0, 1]`; higher reacts faster.
    pub ema_alpha: f32,
    /// Consecutive over-budget frames before stepping down.
    pub downgrade_frames: u32,
    /// Consecutive headroom frames before stepping up.
    pub upgrade_frames: u32,
    /// Frames to wait after any change before the next.
    pub cooldown_frames: u32,
    /// Headroom threshold as a fraction of budget: EMA below
    /// `budget * headroom_ratio` counts toward upgrading.
    pub headroom_ratio: f32,
    pub min_tier: QualityTier,
    pub max_tier: QualityTier,
}

impl Default for ControllerConfig {
    fn default() -> Self {
        ControllerConfig {
            budget_ms: 1000.0 / 60.0,
            ema_alpha: 0.1,
            downgrade_frames: 45,
            upgrade_frames: 600,
            cooldown_frames: 180,
            headroom_ratio: 0.7,
            min_tier: QualityTier::Low,
            max_tier: QualityTier::Ultra,
        }
    }
}

impl ControllerConfig {
    /// Clamp into a usable configuration instead of failing: this
    /// runs on user settings every session.
    pub fn sanitised(&self) -> ControllerConfig {
        let budget_ms = if self.budget_ms.is_finite() && self.budget_ms > 0.0 {
            self.budget_ms
        } else {
            1000.0 / 60.0
        };
        let ema_alpha = if self.ema_alpha.is_finite() {
            self.ema_alpha.clamp(0.01, 1.0)
        } else {
            0.1
        };
        let headroom_ratio = if self.headroom_ratio.is_finite() {
            self.headroom_ratio.clamp(0.1, 0.99)
        } else {
            0.7
        };
        let (min_tier, max_tier) = if self.min_tier <= self.max_tier {
            (self.min_tier, self.max_tier)
        } else {
            (self.max_tier, self.min_tier)
        };
        ControllerConfig {
            budget_ms,
            ema_alpha,
            downgrade_frames: self.downgrade_frames.max(1),
            upgrade_frames: self.upgrade_frames.max(1),
            cooldown_frames: self.cooldown_frames,
            headroom_ratio,
            min_tier,
            max_tier,
        }
    }
}

/// A tier change the controller decided.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TierChange {
    pub from: QualityTier,
    pub to: QualityTier,
    /// EMA frame time (ms) that triggered the change.
    pub ema_frame_ms: f32,
}

/// Stateful runtime controller.
#[derive(Debug, Clone)]
pub struct TierController {
    config: ControllerConfig,
    tier: QualityTier,
    ema_ms: Option<f32>,
    over_frames: u32,
    headroom_frames: u32,
    cooldown_left: u32,
    rejected_samples: u64,
}

impl TierController {
    /// Start at `initial` tier (clamped into the config bounds).
    pub fn new(config: ControllerConfig, initial: QualityTier) -> TierController {
        let config = config.sanitised();
        TierController {
            tier: initial.clamp(config.min_tier, config.max_tier),
            config,
            ema_ms: None,
            over_frames: 0,
            headroom_frames: 0,
            cooldown_left: 0,
            rejected_samples: 0,
        }
    }

    pub fn tier(&self) -> QualityTier {
        self.tier
    }

    pub fn config(&self) -> ControllerConfig {
        self.config
    }

    /// Current EMA frame time, once a sample has been accepted.
    pub fn ema_frame_ms(&self) -> Option<f32> {
        self.ema_ms
    }

    /// Non-finite / non-positive samples ignored so far.
    pub fn rejected_samples(&self) -> u64 {
        self.rejected_samples
    }

    /// Force a tier (user picked it in settings). Resets streaks
    /// and starts a cooldown so the controller does not immediately
    /// fight the user.
    pub fn set_tier(&mut self, tier: QualityTier) {
        self.tier = tier.clamp(self.config.min_tier, self.config.max_tier);
        self.over_frames = 0;
        self.headroom_frames = 0;
        self.cooldown_left = self.config.cooldown_frames;
    }

    /// Feed one frame time. Returns a change when the tier moves.
    pub fn update(&mut self, frame_ms: f32) -> Option<TierChange> {
        if !frame_ms.is_finite() || frame_ms <= 0.0 {
            self.rejected_samples += 1;
            return None;
        }
        let ema = match self.ema_ms {
            None => frame_ms,
            Some(prev) => prev + self.config.ema_alpha * (frame_ms - prev),
        };
        self.ema_ms = Some(ema);

        if self.cooldown_left > 0 {
            self.cooldown_left -= 1;
            self.over_frames = 0;
            self.headroom_frames = 0;
            return None;
        }

        if ema > self.config.budget_ms {
            self.over_frames += 1;
            self.headroom_frames = 0;
        } else if ema < self.config.budget_ms * self.config.headroom_ratio {
            self.headroom_frames += 1;
            self.over_frames = 0;
        } else {
            // In the dead band: neither struggling nor headroom.
            self.over_frames = 0;
            self.headroom_frames = 0;
        }

        if self.over_frames >= self.config.downgrade_frames && self.tier > self.config.min_tier {
            return Some(self.change_to(self.tier.stepped_down(), ema));
        }
        if self.headroom_frames >= self.config.upgrade_frames
            && self.tier < self.config.max_tier
        {
            return Some(self.change_to(self.tier.stepped_up(), ema));
        }
        None
    }

    fn change_to(&mut self, to: QualityTier, ema: f32) -> TierChange {
        let change = TierChange {
            from: self.tier,
            to,
            ema_frame_ms: ema,
        };
        self.tier = to;
        self.over_frames = 0;
        self.headroom_frames = 0;
        self.cooldown_left = self.config.cooldown_frames;
        change
    }
}
