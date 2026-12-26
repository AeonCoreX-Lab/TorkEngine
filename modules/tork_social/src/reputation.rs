//! Faction reputation: a score per faction in [-100, 100] with
//! named tiers, slow decay toward neutral (people forgive and
//! forget at the margins), and threshold queries for dialogue /
//! shop / hostility gating.

use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReputationTier {
    Hated,
    Hostile,
    Unfriendly,
    Neutral,
    Friendly,
    Honoured,
    Revered,
}

pub fn tier_for(score: f32) -> ReputationTier {
    match score {
        s if s <= -75.0 => ReputationTier::Hated,
        s if s <= -40.0 => ReputationTier::Hostile,
        s if s < -10.0 => ReputationTier::Unfriendly,
        s if s <= 10.0 => ReputationTier::Neutral,
        s if s < 40.0 => ReputationTier::Friendly,
        s if s < 75.0 => ReputationTier::Honoured,
        _ => ReputationTier::Revered,
    }
}

#[derive(Debug, Clone, Default)]
pub struct Reputation {
    scores: HashMap<String, f32>,
    /// Points per day the score drifts toward 0.
    pub decay_per_day: f32,
}

impl Reputation {
    pub fn new(decay_per_day: f32) -> Self {
        Reputation { scores: HashMap::new(), decay_per_day: decay_per_day.max(0.0) }
    }

    pub fn score(&self, faction: &str) -> f32 {
        self.scores.get(faction).copied().unwrap_or(0.0)
    }

    pub fn tier(&self, faction: &str) -> ReputationTier {
        tier_for(self.score(faction))
    }

    /// Adjust a faction score; returns the new clamped score.
    pub fn adjust(&mut self, faction: &str, delta: f32) -> f32 {
        let entry = self.scores.entry(faction.to_string()).or_insert(0.0);
        *entry = (*entry + delta).clamp(-100.0, 100.0);
        *entry
    }

    pub fn is_hostile(&self, faction: &str) -> bool {
        self.score(faction) <= -40.0
    }

    /// Advance time: every score drifts toward neutral without
    /// overshooting it.
    pub fn tick_days(&mut self, days: f32) {
        if days <= 0.0 || self.decay_per_day <= 0.0 {
            return;
        }
        let step = self.decay_per_day * days;
        for score in self.scores.values_mut() {
            if *score > 0.0 {
                *score = (*score - step).max(0.0);
            } else if *score < 0.0 {
                *score = (*score + step).min(0.0);
            }
        }
    }

    /// Factions sorted best-first (for a character sheet UI).
    pub fn ranked(&self) -> Vec<(String, f32)> {
        let mut all: Vec<(String, f32)> =
            self.scores.iter().map(|(k, v)| (k.clone(), *v)).collect();
        all.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        all
    }
}
