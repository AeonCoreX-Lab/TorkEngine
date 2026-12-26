//! Quality tiers and initial selection with hysteresis.

use crate::probe::HardwareProbe;

/// Quality tier, ordered Low < Medium < High < Ultra.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum QualityTier {
    Low,
    Medium,
    High,
    Ultra,
}

impl QualityTier {
    pub const ALL: [QualityTier; 4] = [
        QualityTier::Low,
        QualityTier::Medium,
        QualityTier::High,
        QualityTier::Ultra,
    ];

    pub fn name(&self) -> &'static str {
        match self {
            QualityTier::Low => "Low",
            QualityTier::Medium => "Medium",
            QualityTier::High => "High",
            QualityTier::Ultra => "Ultra",
        }
    }

    /// One step up, saturating at Ultra.
    pub fn stepped_up(&self) -> QualityTier {
        match self {
            QualityTier::Low => QualityTier::Medium,
            QualityTier::Medium => QualityTier::High,
            QualityTier::High => QualityTier::Ultra,
            QualityTier::Ultra => QualityTier::Ultra,
        }
    }

    /// One step down, saturating at Low.
    pub fn stepped_down(&self) -> QualityTier {
        match self {
            QualityTier::Low => QualityTier::Low,
            QualityTier::Medium => QualityTier::Low,
            QualityTier::High => QualityTier::Medium,
            QualityTier::Ultra => QualityTier::High,
        }
    }

    /// Minimum probe score for this tier (before VRAM gates).
    pub fn score_threshold(&self) -> f32 {
        match self {
            QualityTier::Low => 0.0,
            QualityTier::Medium => 35.0,
            QualityTier::High => 65.0,
            QualityTier::Ultra => 95.0,
        }
    }

    /// Minimum effective VRAM for this tier. Texture budgets in the
    /// settings matrix assume at least this much; a fast GPU with
    /// little VRAM is capped by memory, not compute.
    pub fn min_vram_mb(&self) -> u32 {
        match self {
            QualityTier::Low => 0,
            QualityTier::Medium => 2048,
            QualityTier::High => 4096,
            QualityTier::Ultra => 8192,
        }
    }
}

/// Pick the starting tier for a probe: highest tier whose score
/// threshold and VRAM gate both pass.
pub fn select_tier(probe: &HardwareProbe) -> QualityTier {
    let score = probe.score();
    let vram = probe.effective_vram_mb();
    let mut best = QualityTier::Low;
    for tier in QualityTier::ALL {
        if score >= tier.score_threshold() && vram >= tier.min_vram_mb() {
            best = tier;
        }
    }
    best
}

/// Stateful selector with hysteresis, for re-evaluating a probe
/// (driver update, eGPU plugged in, second launch): the tier only
/// moves when the score crosses the relevant threshold by
/// `margin`, so borderline hardware keeps its tier instead of
/// flipping between sessions. VRAM gates always apply immediately
/// downward (memory is a hard limit), hysteresis only damps
/// score-driven moves.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TierSelector {
    current: QualityTier,
    margin: f32,
}

impl TierSelector {
    /// Start from the probe's selected tier. `margin` is in score
    /// points; non-finite/negative margins become 0.
    pub fn new(probe: &HardwareProbe, margin: f32) -> TierSelector {
        TierSelector {
            current: select_tier(probe),
            margin: if margin.is_finite() {
                margin.max(0.0)
            } else {
                0.0
            },
        }
    }

    pub fn current(&self) -> QualityTier {
        self.current
    }

    /// Re-evaluate against a fresh probe; returns the (possibly
    /// unchanged) tier.
    pub fn update(&mut self, probe: &HardwareProbe) -> QualityTier {
        let raw = select_tier(probe);
        if raw == self.current {
            return self.current;
        }
        let score = probe.score();
        if raw > self.current {
            // Moving up: require clearing the target threshold by
            // the margin.
            if score >= raw.score_threshold() + self.margin {
                self.current = raw;
            }
        } else {
            // Moving down: VRAM gate failure is immediate; a pure
            // score dip must fall below the current threshold by
            // the margin.
            let vram_ok = probe.effective_vram_mb() >= self.current.min_vram_mb();
            if !vram_ok || score < self.current.score_threshold() - self.margin {
                self.current = raw;
            }
        }
        self.current
    }
}
