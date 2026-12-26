//! Context-aware ambient encounter director: how strangers react
//! to the player depends on honor, appearance state and whether a
//! weapon is drawn — producing greet / wary / fear / attack weights
//! that are then rolled deterministically.

use crate::reputation::HonorBand;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Appearance {
    Clean,
    Dirty,
    Bloodied,
    Masked,
    Uniformed, // recognised authority / faction garb
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reaction {
    Greet,
    Wary,
    Fear,
    Attack,
}

#[derive(Clone, Copy, Debug)]
pub struct EncounterContext {
    pub honor: f32,
    pub appearance: Appearance,
    pub weapon_drawn: bool,
    /// Standing with the encountered group, [-100, 100].
    pub faction_standing: f32,
    /// Scavenger pressure nearby (from persistent corpses), >= 0.
    pub scavenger_pressure: f32,
    /// Number of witnesses/companions with the strangers.
    pub group_size: u32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ReactionWeights {
    pub greet: f32,
    pub wary: f32,
    pub fear: f32,
    pub attack: f32,
}

impl ReactionWeights {
    pub fn total(&self) -> f32 {
        self.greet + self.wary + self.fear + self.attack
    }
    pub fn normalised(&self) -> Self {
        let t = self.total().max(1e-6);
        Self { greet: self.greet / t, wary: self.wary / t, fear: self.fear / t, attack: self.attack / t }
    }
    /// Roll with a uniform value in [0,1) supplied by the caller's RNG.
    pub fn roll(&self, u: f32) -> Reaction {
        let n = self.normalised();
        let u = u.clamp(0.0, 0.999_999);
        if u < n.greet {
            Reaction::Greet
        } else if u < n.greet + n.wary {
            Reaction::Wary
        } else if u < n.greet + n.wary + n.fear {
            Reaction::Fear
        } else {
            Reaction::Attack
        }
    }
    pub fn most_likely(&self) -> Reaction {
        let n = self.normalised();
        let mut best = (Reaction::Greet, n.greet);
        for (r, w) in [(Reaction::Wary, n.wary), (Reaction::Fear, n.fear), (Reaction::Attack, n.attack)] {
            if w > best.1 {
                best = (r, w);
            }
        }
        best.0
    }
}

pub fn reaction_weights(ctx: &EncounterContext) -> ReactionWeights {
    let mut w = ReactionWeights { greet: 1.0, wary: 1.0, fear: 0.1, attack: 0.05 };
    match HonorBand::from_score(ctx.honor) {
        HonorBand::Hero => {
            w.greet += 2.0;
            w.fear *= 0.5;
        }
        HonorBand::Honorable => w.greet += 1.0,
        HonorBand::Neutral => {}
        HonorBand::Dishonorable => {
            w.greet *= 0.4;
            w.wary += 1.0;
            w.fear += 0.5;
        }
        HonorBand::Villain => {
            w.greet *= 0.1;
            w.wary += 0.5;
            w.fear += 2.0;
            w.attack += 0.3;
        }
    }
    match ctx.appearance {
        Appearance::Clean => w.greet += 0.3,
        Appearance::Dirty => {
            w.greet *= 0.8;
            w.wary += 0.3;
        }
        Appearance::Bloodied => {
            w.greet *= 0.3;
            w.fear += 1.2;
            w.wary += 0.8;
        }
        Appearance::Masked => {
            w.greet *= 0.5;
            w.wary += 1.0;
            w.fear += 0.4;
        }
        Appearance::Uniformed => {
            w.greet += 0.5;
            w.attack *= 0.5;
        }
    }
    if ctx.weapon_drawn {
        w.greet *= 0.2;
        w.wary += 1.0;
        w.fear += 1.0;
        // A drawn weapon against a large group invites a fight;
        // against a lone traveller it mostly frightens.
        if ctx.group_size >= 4 {
            w.attack += 0.8;
        }
    }
    // Faction standing dominates when extreme.
    if ctx.faction_standing <= -50.0 {
        w.attack += 3.0;
        w.greet *= 0.1;
    } else if ctx.faction_standing >= 50.0 {
        w.greet += 2.0;
        w.attack *= 0.2;
    }
    // Scavengers near corpses are jumpy and territorial.
    if ctx.scavenger_pressure > 0.5 {
        w.wary += ctx.scavenger_pressure;
        w.attack += 0.2 * ctx.scavenger_pressure;
    }
    w
}

/// Ambient encounter *kind* selection for the director tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AmbientKind {
    None,
    Travellers,
    Scavengers,
    Patrol,
    Ambush,
}

/// Pick what spawns nearby. `u` is a uniform roll in [0,1).
/// Scavenger pressure and villain honor pull the table toward
/// scavengers/ambush; hero honor pulls toward friendly travellers.
pub fn pick_ambient(ctx: &EncounterContext, u: f32) -> AmbientKind {
    let mut travellers = 1.0f32;
    let mut scavengers = 0.1 + ctx.scavenger_pressure * 1.5;
    let mut patrol = 0.4f32;
    let mut ambush = 0.05f32;
    match HonorBand::from_score(ctx.honor) {
        HonorBand::Hero | HonorBand::Honorable => travellers += 0.8,
        HonorBand::Villain => {
            ambush += 0.6;
            patrol += 0.6; // law hunts villains
        }
        HonorBand::Dishonorable => ambush += 0.25,
        HonorBand::Neutral => {}
    }
    if ctx.faction_standing <= -50.0 {
        ambush += 1.0;
    }
    let none = 2.0f32;
    let total = none + travellers + scavengers + patrol + ambush;
    let mut r = u.clamp(0.0, 0.999_999) * total;
    for (kind, weight) in [
        (AmbientKind::None, none),
        (AmbientKind::Travellers, travellers),
        (AmbientKind::Scavengers, scavengers),
        (AmbientKind::Patrol, patrol),
        (AmbientKind::Ambush, ambush),
    ] {
        if r < weight {
            return kind;
        }
        r -= weight;
    }
    AmbientKind::None
}
