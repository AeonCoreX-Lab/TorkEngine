//! World evolution timeline: a settlement grows over game time.
//!
//! Camp -> hamlet -> village -> town. Promotion is never instant: a
//! settlement must *sustain* the next stage's population, building
//! count and food surplus for a number of game days (a one-day
//! festival crowd does not found a town). Collapse works the other
//! way — if population falls far below the current stage's floor for
//! a sustained period, the settlement regresses one stage (the
//! abandoned-town arc). Every transition is recorded in a history
//! the journal / codex UI can narrate.

use crate::clamp_f64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SettlementStage {
    Camp,
    Hamlet,
    Village,
    Town,
}

impl SettlementStage {
    pub fn name(self) -> &'static str {
        match self {
            SettlementStage::Camp => "camp",
            SettlementStage::Hamlet => "hamlet",
            SettlementStage::Village => "village",
            SettlementStage::Town => "town",
        }
    }

    pub fn next(self) -> Option<SettlementStage> {
        match self {
            SettlementStage::Camp => Some(SettlementStage::Hamlet),
            SettlementStage::Hamlet => Some(SettlementStage::Village),
            SettlementStage::Village => Some(SettlementStage::Town),
            SettlementStage::Town => None,
        }
    }

    pub fn previous(self) -> Option<SettlementStage> {
        match self {
            SettlementStage::Camp => None,
            SettlementStage::Hamlet => Some(SettlementStage::Camp),
            SettlementStage::Village => Some(SettlementStage::Hamlet),
            SettlementStage::Town => Some(SettlementStage::Village),
        }
    }

    /// Requirements to *enter* this stage.
    pub fn requirements(self) -> StageRequirements {
        match self {
            SettlementStage::Camp => StageRequirements {
                population: 1,
                buildings: 1,
                food_surplus_per_day: 0.0,
                sustain_days: 0.0,
            },
            SettlementStage::Hamlet => StageRequirements {
                population: 12,
                buildings: 5,
                food_surplus_per_day: 2.0,
                sustain_days: 7.0,
            },
            SettlementStage::Village => StageRequirements {
                population: 60,
                buildings: 20,
                food_surplus_per_day: 10.0,
                sustain_days: 14.0,
            },
            SettlementStage::Town => StageRequirements {
                population: 300,
                buildings: 80,
                food_surplus_per_day: 50.0,
                sustain_days: 30.0,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StageRequirements {
    pub population: u32,
    pub buildings: u32,
    pub food_surplus_per_day: f64,
    /// Days the requirements must hold continuously before promotion.
    pub sustain_days: f64,
}

impl StageRequirements {
    pub fn met_by(&self, inputs: &TimelineInputs) -> bool {
        inputs.population >= self.population
            && inputs.buildings >= self.buildings
            && inputs.food_surplus_per_day >= self.food_surplus_per_day
    }

    /// 0..1 progress: the weakest of the three ratios (food surplus
    /// is ignored when the requirement is zero).
    pub fn progress(&self, inputs: &TimelineInputs) -> f64 {
        let pop = inputs.population as f64 / self.population.max(1) as f64;
        let bld = inputs.buildings as f64 / self.buildings.max(1) as f64;
        let food = if self.food_surplus_per_day > 0.0 {
            inputs.food_surplus_per_day / self.food_surplus_per_day
        } else {
            1.0
        };
        clamp_f64(pop.min(bld).min(food), 0.0, 1.0)
    }
}

/// Live settlement numbers fed in by the simulation each step.
#[derive(Debug, Clone, Copy, Default)]
pub struct TimelineInputs {
    pub population: u32,
    pub buildings: u32,
    /// Food produced minus food eaten, per game day.
    pub food_surplus_per_day: f64,
    /// 0..1 safety (walls, guards, no recent raids). Low safety
    /// stalls promotion even if the numbers look good.
    pub safety: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StageTransition {
    pub from: SettlementStage,
    pub to: SettlementStage,
    /// Game day (since timeline start) the transition happened.
    pub at_day: f64,
}

/// One settlement's evolution over game time.
#[derive(Debug, Clone)]
pub struct SettlementTimeline {
    stage: SettlementStage,
    /// Total game days since founding.
    pub days_elapsed: f64,
    /// Days spent in the current stage.
    pub stage_age_days: f64,
    /// Consecutive days the next stage's requirements have held.
    qualifying_days: f64,
    /// Consecutive days spent far below this stage's floor.
    collapsing_days: f64,
    history: Vec<StageTransition>,
    last_inputs: TimelineInputs,
}

/// Safety below this stalls promotion.
pub const MIN_SAFETY_FOR_PROMOTION: f64 = 0.35;
/// Population below this fraction of the stage floor = collapsing.
pub const COLLAPSE_FRACTION: f64 = 0.4;
/// Days of collapse before regressing one stage.
pub const COLLAPSE_DAYS: f64 = 14.0;

impl Default for SettlementTimeline {
    fn default() -> Self {
        SettlementTimeline::new()
    }
}

impl SettlementTimeline {
    /// A freshly founded camp.
    pub fn new() -> Self {
        SettlementTimeline {
            stage: SettlementStage::Camp,
            days_elapsed: 0.0,
            stage_age_days: 0.0,
            qualifying_days: 0.0,
            collapsing_days: 0.0,
            history: Vec::new(),
            last_inputs: TimelineInputs::default(),
        }
    }

    /// Start directly at a stage (pre-placed towns in a shipped map).
    pub fn at_stage(stage: SettlementStage) -> Self {
        let mut t = SettlementTimeline::new();
        t.stage = stage;
        t
    }

    pub fn stage(&self) -> SettlementStage {
        self.stage
    }

    pub fn history(&self) -> &[StageTransition] {
        &self.history
    }

    /// 0..1 progress toward the next stage from the last inputs
    /// (1.0 at Town, the final stage).
    pub fn progress_to_next(&self) -> f64 {
        match self.stage.next() {
            None => 1.0,
            Some(next) => next.requirements().progress(&self.last_inputs),
        }
    }

    /// Advance game time. Returns the transition if one happened.
    pub fn advance(&mut self, dt_days: f64, inputs: TimelineInputs) -> Option<StageTransition> {
        let dt = clamp_f64(dt_days, 0.0, 3650.0);
        if dt == 0.0 {
            self.last_inputs = inputs;
            return None;
        }
        self.last_inputs = inputs;
        self.days_elapsed += dt;
        self.stage_age_days += dt;

        // Collapse check first: a dying town does not get promoted.
        let floor = self.stage.requirements().population as f64;
        if self.stage != SettlementStage::Camp
            && (inputs.population as f64) < floor * COLLAPSE_FRACTION
        {
            self.collapsing_days += dt;
            self.qualifying_days = 0.0;
            if self.collapsing_days >= COLLAPSE_DAYS {
                if let Some(prev) = self.stage.previous() {
                    return Some(self.transition(prev));
                }
            }
            return None;
        }
        self.collapsing_days = 0.0;

        let next = self.stage.next()?;
        let req = next.requirements();
        if req.met_by(&inputs) && inputs.safety >= MIN_SAFETY_FOR_PROMOTION {
            self.qualifying_days += dt;
            if self.qualifying_days >= req.sustain_days {
                return Some(self.transition(next));
            }
        } else {
            // Requirements lapsed: the sustain clock restarts. This
            // is what stops a spike from founding a town.
            self.qualifying_days = 0.0;
        }
        None
    }

    fn transition(&mut self, to: SettlementStage) -> StageTransition {
        let t = StageTransition {
            from: self.stage,
            to,
            at_day: self.days_elapsed,
        };
        self.stage = to;
        self.stage_age_days = 0.0;
        self.qualifying_days = 0.0;
        self.collapsing_days = 0.0;
        self.history.push(t);
        t
    }

    /// Days of sustained qualification still needed for promotion,
    /// given the last inputs kept holding (`None` at Town or when
    /// requirements are not currently met).
    pub fn days_until_promotion(&self) -> Option<f64> {
        let next = self.stage.next()?;
        let req = next.requirements();
        if req.met_by(&self.last_inputs) && self.last_inputs.safety >= MIN_SAFETY_FOR_PROMOTION {
            Some((req.sustain_days - self.qualifying_days).max(0.0))
        } else {
            None
        }
    }
}
