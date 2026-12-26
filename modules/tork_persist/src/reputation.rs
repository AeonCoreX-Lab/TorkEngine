//! Reputation / honor model: a global honor score plus per-faction
//! standing, both in [-100, 100], drifting slowly back toward
//! neutral so old deeds fade but do not vanish instantly.

use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HonorBand {
    Villain,
    Dishonorable,
    Neutral,
    Honorable,
    Hero,
}

impl HonorBand {
    pub fn from_score(score: f32) -> Self {
        if score <= -60.0 {
            HonorBand::Villain
        } else if score <= -20.0 {
            HonorBand::Dishonorable
        } else if score < 20.0 {
            HonorBand::Neutral
        } else if score < 60.0 {
            HonorBand::Honorable
        } else {
            HonorBand::Hero
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Reputation {
    pub honor: f32,
    factions: HashMap<u32, f32>,
}

impl Reputation {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn band(&self) -> HonorBand {
        HonorBand::from_score(self.honor)
    }

    /// Record a deed: `honor_delta` moves global honor; when a
    /// faction is given its standing moves by `faction_delta`.
    pub fn deed(&mut self, honor_delta: f32, faction: Option<u32>, faction_delta: f32) {
        self.honor = (self.honor + honor_delta).clamp(-100.0, 100.0);
        if let Some(f) = faction {
            let e = self.factions.entry(f).or_insert(0.0);
            *e = (*e + faction_delta).clamp(-100.0, 100.0);
        }
    }

    pub fn faction_standing(&self, faction: u32) -> f32 {
        self.factions.get(&faction).copied().unwrap_or(0.0)
    }

    pub fn is_hostile(&self, faction: u32) -> bool {
        self.faction_standing(faction) <= -50.0
    }

    /// Slow drift toward neutral: `rate` fraction per game day.
    pub fn decay(&mut self, days: f32, rate_per_day: f32) {
        let keep = (1.0 - rate_per_day.clamp(0.0, 1.0)).powf(days.max(0.0));
        self.honor *= keep;
        for v in self.factions.values_mut() {
            *v *= keep;
        }
    }
}
