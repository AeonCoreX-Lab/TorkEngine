//! Per-pass frame budget governor with thermal awareness.
//!
//! Study takeaway (Unity Adaptive Performance / Unreal scalability
//! groups, public docs; own design): a single quality tier is too
//! blunt. What keeps a phone at a stable frame rate without
//! looking worse than it must is *per-feature* scaling driven by
//! measured pass times and thermal state, degrading the features
//! with the lowest visual impact per millisecond saved first —
//! dynamic resolution before shadow distance, shadow distance
//! before geometry detail.
//!
//! This module is the decision layer only: the renderer reports
//! pass timings, the governor returns ordered degrade/restore
//! actions. Deterministic, clock-free.

/// Render passes the governor can reason about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PassKind {
    Geometry,
    Shadows,
    GlobalIllumination,
    Reflections,
    Translucency,
    Particles,
    PostProcess,
    Ui,
}

impl PassKind {
    pub const ALL: [PassKind; 8] = [
        PassKind::Geometry,
        PassKind::Shadows,
        PassKind::GlobalIllumination,
        PassKind::Reflections,
        PassKind::Translucency,
        PassKind::Particles,
        PassKind::PostProcess,
        PassKind::Ui,
    ];

    pub fn name(&self) -> &'static str {
        match self {
            PassKind::Geometry => "Geometry",
            PassKind::Shadows => "Shadows",
            PassKind::GlobalIllumination => "GlobalIllumination",
            PassKind::Reflections => "Reflections",
            PassKind::Translucency => "Translucency",
            PassKind::Particles => "Particles",
            PassKind::PostProcess => "PostProcess",
            PassKind::Ui => "Ui",
        }
    }

    /// Share of a 60 FPS frame this pass may spend before it is
    /// considered over budget. Shares sum to 1.0.
    pub fn budget_share(&self) -> f32 {
        match self {
            PassKind::Geometry => 0.34,
            PassKind::Shadows => 0.14,
            PassKind::GlobalIllumination => 0.16,
            PassKind::Reflections => 0.08,
            PassKind::Translucency => 0.08,
            PassKind::Particles => 0.06,
            PassKind::PostProcess => 0.10,
            PassKind::Ui => 0.04,
        }
    }
}

/// Measured time for one pass in one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PassTiming {
    pub pass: PassKind,
    pub ms: f32,
}

/// Device thermal state as reported by the platform layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ThermalState {
    Nominal,
    Warm,
    Hot,
    Critical,
}

impl ThermalState {
    /// Fraction of the nominal frame budget the governor targets
    /// in this state. Hot devices get headroom *before* the OS
    /// throttles clocks, which is when frame times cliff.
    pub fn budget_factor(&self) -> f32 {
        match self {
            ThermalState::Nominal => 1.0,
            ThermalState::Warm => 0.9,
            ThermalState::Hot => 0.75,
            ThermalState::Critical => 0.55,
        }
    }
}

/// One quality lever the governor can pull, cheapest-looking
/// first. Ordering is the product decision: resolution and
/// reflection/GI density degrade gracefully; geometry LOD and
/// view distance are what players actually notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DegradeAction {
    /// Lower dynamic render scale one step.
    DynamicResolution,
    /// Halve reflection probe / screen-space reflection quality.
    ReflectionQuality,
    /// Reduce GI probe density / cascade update rate.
    GiDensity,
    /// Shorten shadow distance, then drop a cascade.
    ShadowDistance,
    /// Reduce particle spawn budget.
    ParticleBudget,
    /// Reduce foliage density / view distance.
    FoliageDensity,
    /// Bias mesh LODs coarser.
    LodBias,
    /// Last resort: cap frame rate (30) to stop thermal runaway.
    FrameRateCap,
}

impl DegradeAction {
    pub const ORDER: [DegradeAction; 8] = [
        DegradeAction::DynamicResolution,
        DegradeAction::ReflectionQuality,
        DegradeAction::GiDensity,
        DegradeAction::ShadowDistance,
        DegradeAction::ParticleBudget,
        DegradeAction::FoliageDensity,
        DegradeAction::LodBias,
        DegradeAction::FrameRateCap,
    ];

    /// Which pass this lever relieves (for bottleneck matching).
    pub fn relieves(&self) -> PassKind {
        match self {
            DegradeAction::DynamicResolution => PassKind::Geometry,
            DegradeAction::ReflectionQuality => PassKind::Reflections,
            DegradeAction::GiDensity => PassKind::GlobalIllumination,
            DegradeAction::ShadowDistance => PassKind::Shadows,
            DegradeAction::ParticleBudget => PassKind::Particles,
            DegradeAction::FoliageDensity => PassKind::Geometry,
            DegradeAction::LodBias => PassKind::Geometry,
            DegradeAction::FrameRateCap => PassKind::PostProcess,
        }
    }
}

/// Governor verdict for one evaluation window.
#[derive(Debug, Clone, PartialEq)]
pub struct BudgetVerdict {
    pub total_ms: f32,
    pub effective_budget_ms: f32,
    pub over_budget: bool,
    /// Pass furthest over its share, if any.
    pub bottleneck: Option<PassKind>,
    /// Actions to apply now, in order. Empty when in budget.
    pub actions: Vec<DegradeAction>,
}

/// Evaluate one frame's pass timings against `target_ms`
/// (e.g. 16.67 for 60 FPS) under a thermal state.
///
/// Action selection: levers relieving the bottleneck pass come
/// first (in visual-impact order), then the remaining levers in
/// order, until the estimated saving covers the overrun. Savings
/// are coarse documented estimates — the renderer re-measures
/// next window, so the governor converges instead of guessing
/// once. Critical thermals always include the frame-rate cap.
pub fn evaluate(timings: &[PassTiming], target_ms: f32, thermal: ThermalState) -> BudgetVerdict {
    let target = if target_ms.is_finite() && target_ms > 0.0 {
        target_ms
    } else {
        1000.0 / 60.0
    };
    let effective = target * thermal.budget_factor();
    let mut total = 0.0f32;
    let mut worst: Option<(PassKind, f32)> = None;
    for t in timings {
        if !t.ms.is_finite() || t.ms < 0.0 {
            continue;
        }
        total += t.ms;
        let share_ms = effective * t.pass.budget_share();
        let over = t.ms - share_ms;
        if over > 0.0 && worst.map(|(_, w)| over > w).unwrap_or(true) {
            worst = Some((t.pass, over));
        }
    }
    let over_budget = total > effective;
    let mut actions = Vec::new();
    if over_budget {
        let overrun = total - effective;
        let bottleneck = worst.map(|(p, _)| p);
        let mut ordered: Vec<DegradeAction> = DegradeAction::ORDER
            .iter()
            .copied()
            .filter(|a| Some(a.relieves()) == bottleneck)
            .collect();
        ordered.extend(
            DegradeAction::ORDER
                .iter()
                .copied()
                .filter(|a| Some(a.relieves()) != bottleneck),
        );
        // Coarse saving estimate per lever as a share of frame.
        let saving_share = |a: DegradeAction| match a {
            DegradeAction::DynamicResolution => 0.18,
            DegradeAction::ReflectionQuality => 0.05,
            DegradeAction::GiDensity => 0.08,
            DegradeAction::ShadowDistance => 0.07,
            DegradeAction::ParticleBudget => 0.03,
            DegradeAction::FoliageDensity => 0.08,
            DegradeAction::LodBias => 0.10,
            DegradeAction::FrameRateCap => 0.50,
        };
        let mut covered = 0.0f32;
        for action in ordered {
            if covered >= overrun {
                break;
            }
            covered += effective * saving_share(action);
            actions.push(action);
        }
        if thermal == ThermalState::Critical && !actions.contains(&DegradeAction::FrameRateCap) {
            actions.push(DegradeAction::FrameRateCap);
        }
    }
    BudgetVerdict {
        total_ms: total,
        effective_budget_ms: effective,
        over_budget,
        bottleneck: worst.map(|(p, _)| p),
        actions,
    }
}

/// Dynamic resolution controller: render scale in `[min, 1.0]`,
/// moved in small steps with a dead band so it does not hunt.
/// Resolution is the first lever because a 0.85 scale with a good
/// upscaler is nearly invisible, while the pixel saving is real.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DynamicResolution {
    scale: f32,
    pub min_scale: f32,
    pub step: f32,
}

impl Default for DynamicResolution {
    fn default() -> Self {
        DynamicResolution {
            scale: 1.0,
            min_scale: 0.5,
            step: 0.05,
        }
    }
}

impl DynamicResolution {
    pub fn new(min_scale: f32, step: f32) -> Self {
        DynamicResolution {
            scale: 1.0,
            min_scale: if min_scale.is_finite() {
                min_scale.clamp(0.25, 1.0)
            } else {
                0.5
            },
            step: if step.is_finite() {
                step.clamp(0.01, 0.25)
            } else {
                0.05
            },
        }
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// Feed EMA frame time vs budget. Returns the new scale when
    /// it changed. Dead band `[0.85, 1.0] x budget` holds steady.
    pub fn update(&mut self, ema_frame_ms: f32, budget_ms: f32) -> Option<f32> {
        if !ema_frame_ms.is_finite() || !budget_ms.is_finite() || budget_ms <= 0.0 {
            return None;
        }
        let ratio = ema_frame_ms / budget_ms;
        if ratio > 1.0 && self.scale > self.min_scale {
            // Severe overrun steps twice — relief now, polish later.
            let steps = if ratio > 1.4 { 2.0 } else { 1.0 };
            self.scale = (self.scale - self.step * steps).max(self.min_scale);
            Some(self.scale)
        } else if ratio < 0.85 && self.scale < 1.0 {
            self.scale = (self.scale + self.step).min(1.0);
            Some(self.scale)
        } else {
            None
        }
    }
}
