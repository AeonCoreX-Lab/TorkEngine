//! Stimulus memory: remembered sights/sounds with exponential
//! decay, merging of nearby same-kind stimuli, and strongest /
//! freshest queries for AI decision-making ("last known position"
//! search behaviour falls out of this).

use crate::geometry::Vec2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StimulusKind {
    Sight,
    Sound,
    Damage,
    AllyDown,
    Custom(u32),
}

#[derive(Clone, Copy, Debug)]
pub struct Stimulus {
    pub kind: StimulusKind,
    pub position: Vec2,
    /// Current strength after decay (starts at reported strength).
    pub strength: f32,
    /// Age in seconds since last refreshed.
    pub age_s: f32,
    /// Entity that caused it, if known (caller-defined id).
    pub source: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct StimulusMemory {
    stimuli: Vec<Stimulus>,
    /// Exponential decay time constant, seconds.
    pub decay_tau_s: f32,
    /// Below this strength a stimulus is forgotten.
    pub forget_threshold: f32,
    /// Same-kind stimuli within this radius merge into one.
    pub merge_radius_m: f32,
    pub capacity: usize,
}

impl Default for StimulusMemory {
    fn default() -> Self {
        StimulusMemory {
            stimuli: Vec::new(),
            decay_tau_s: 12.0,
            forget_threshold: 0.03,
            merge_radius_m: 3.0,
            capacity: 32,
        }
    }
}

impl StimulusMemory {
    pub fn new() -> Self {
        StimulusMemory::default()
    }

    /// Report a stimulus. Merges with a nearby same-kind memory
    /// (refreshing it) instead of duplicating.
    pub fn report(
        &mut self,
        kind: StimulusKind,
        position: Vec2,
        strength: f32,
        source: Option<u64>,
    ) {
        for s in self.stimuli.iter_mut() {
            if s.kind == kind && s.position.distance(position) <= self.merge_radius_m {
                // Weighted move toward the new report; strength
                // refreshes to at least the new value.
                let w = (strength / (strength + s.strength)).clamp(0.0, 1.0);
                s.position = s.position + (position - s.position).scale(w);
                s.strength = s.strength.max(strength);
                s.age_s = 0.0;
                s.source = source.or(s.source);
                return;
            }
        }
        if self.stimuli.len() >= self.capacity {
            // Evict the weakest memory to make room.
            if let Some((idx, _)) = self
                .stimuli
                .iter()
                .enumerate()
                .min_by(|a, b| a.1.strength.total_cmp(&b.1.strength))
            {
                self.stimuli.remove(idx);
            }
        }
        self.stimuli.push(Stimulus {
            kind,
            position,
            strength,
            age_s: 0.0,
            source,
        });
    }

    /// Age all memories; forget decayed ones.
    pub fn tick(&mut self, dt: f32) {
        let decay = (-dt / self.decay_tau_s.max(0.01)).exp();
        for s in self.stimuli.iter_mut() {
            s.age_s += dt;
            s.strength *= decay;
        }
        let threshold = self.forget_threshold;
        self.stimuli.retain(|s| s.strength >= threshold);
    }

    pub fn strongest(&self, kind: Option<StimulusKind>) -> Option<&Stimulus> {
        self.stimuli
            .iter()
            .filter(|s| kind.map(|k| s.kind == k).unwrap_or(true))
            .max_by(|a, b| a.strength.total_cmp(&b.strength))
    }

    pub fn freshest(&self, kind: Option<StimulusKind>) -> Option<&Stimulus> {
        self.stimuli
            .iter()
            .filter(|s| kind.map(|k| s.kind == k).unwrap_or(true))
            .min_by(|a, b| a.age_s.total_cmp(&b.age_s))
    }

    /// Last known position of a specific entity, if remembered.
    pub fn last_known_position(&self, source: u64) -> Option<Vec2> {
        self.stimuli
            .iter()
            .filter(|s| s.source == Some(source))
            .max_by(|a, b| a.strength.total_cmp(&b.strength))
            .map(|s| s.position)
    }

    pub fn len(&self) -> usize {
        self.stimuli.len()
    }
    pub fn is_empty(&self) -> bool {
        self.stimuli.is_empty()
    }
    pub fn all(&self) -> &[Stimulus] {
        &self.stimuli
    }
    pub fn clear(&mut self) {
        self.stimuli.clear();
    }
}
