//! Breeding trait inheritance, deterministic from a seed.
//!
//! Same parents + same seed + same config = same offspring, always.
//! That makes breeding outcomes reproducible for replays, anti-cheat
//! verification (server re-rolls from the seed) and tests.
//!
//! Inheritance model:
//! - Species: same-species parents give that species; mixed parents
//!   give the lower-id parent's species flagged as a hybrid (the
//!   caller maps hybrid combos to real species data if it has any).
//! - Traits: the union of both parents' traits is shuffled by the
//!   seeded stream and up to `max_traits` are inherited, each with
//!   `trait_inherit_chance`; a mutation may add a fresh trait from
//!   the pool or shift an inherited trait's tier by one.
//! - Stats (IV-style 0..=31 per stat): each stat picks parent A,
//!   parent B, or the rounded average, then a small jitter.

use crate::{clamp_f64, Rng};

/// A heritable trait (passive skill). `tier` is signed: negative
/// tiers are detrimental traits, which breeding can pass on too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Trait {
    pub id: u32,
    pub tier: i8,
}

impl Trait {
    pub fn new(id: u32, tier: i8) -> Trait {
        Trait {
            id,
            tier: tier.clamp(-3, 3),
        }
    }
}

/// Stat indices: [hp, attack, defense, speed].
pub const STAT_COUNT: usize = 4;

#[derive(Debug, Clone)]
pub struct Parent {
    pub species_id: u32,
    pub traits: Vec<Trait>,
    /// IV-style stat values, each 0..=31.
    pub stats: [u8; STAT_COUNT],
}

impl Parent {
    pub fn new(species_id: u32, traits: Vec<Trait>, stats: [u8; STAT_COUNT]) -> Parent {
        Parent {
            species_id,
            traits,
            stats: stats.map(|s| s.min(31)),
        }
    }
}

#[derive(Debug, Clone)]
pub struct BreedingConfig {
    pub max_traits: usize,
    /// Chance each parental trait is inherited.
    pub trait_inherit_chance: f64,
    /// Chance of one mutation event (new trait or tier shift).
    pub mutation_chance: f64,
    /// Trait ids a mutation can introduce.
    pub mutation_pool: Vec<u32>,
}

impl Default for BreedingConfig {
    fn default() -> Self {
        BreedingConfig {
            max_traits: 4,
            trait_inherit_chance: 0.7,
            mutation_chance: 0.08,
            mutation_pool: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Offspring {
    pub species_id: u32,
    /// Parents were different species.
    pub hybrid: bool,
    pub traits: Vec<Trait>,
    pub stats: [u8; STAT_COUNT],
    /// A mutation event happened (new trait or tier shift).
    pub mutated: bool,
    /// The seed that produced this offspring (store it for replay).
    pub seed: u64,
}

/// Breed two parents. Deterministic in `(a, b, config, seed)`.
pub fn breed(a: &Parent, b: &Parent, config: &BreedingConfig, seed: u64) -> Offspring {
    let mut rng = Rng::new(seed);

    let hybrid = a.species_id != b.species_id;
    let species_id = a.species_id.min(b.species_id);

    // Union of parental traits, deduped by id (keep the higher tier
    // when both parents carry the same trait).
    let mut pool: Vec<Trait> = Vec::new();
    for t in a.traits.iter().chain(b.traits.iter()) {
        match pool.iter_mut().find(|p| p.id == t.id) {
            Some(existing) => existing.tier = existing.tier.max(t.tier),
            None => pool.push(*t),
        }
    }
    // Seeded Fisher-Yates shuffle so trait order (and therefore
    // which traits survive the cap) is seed-dependent but stable.
    for i in (1..pool.len()).rev() {
        let j = rng.below((i + 1) as u64) as usize;
        pool.swap(i, j);
    }
    let inherit_p = clamp_f64(config.trait_inherit_chance, 0.0, 1.0);
    let mut traits: Vec<Trait> = Vec::new();
    for t in pool {
        if traits.len() >= config.max_traits {
            break;
        }
        if rng.chance(inherit_p) {
            traits.push(t);
        }
    }

    // Mutation: prefer introducing a new trait from the pool; if the
    // pool is empty/exhausted, shift an inherited trait's tier.
    let mut mutated = false;
    if rng.chance(clamp_f64(config.mutation_chance, 0.0, 1.0)) {
        let fresh: Vec<u32> = config
            .mutation_pool
            .iter()
            .copied()
            .filter(|id| !traits.iter().any(|t| t.id == *id))
            .collect();
        if !fresh.is_empty() && traits.len() < config.max_traits {
            let id = fresh[rng.below(fresh.len() as u64) as usize];
            let tier = if rng.chance(0.25) { 2 } else { 1 };
            traits.push(Trait::new(id, tier));
            mutated = true;
        } else if !traits.is_empty() {
            let idx = rng.below(traits.len() as u64) as usize;
            let delta: i8 = if rng.chance(0.6) { 1 } else { -1 };
            let new_tier = (traits[idx].tier + delta).clamp(-3, 3);
            if new_tier != traits[idx].tier {
                traits[idx].tier = new_tier;
                mutated = true;
            }
        }
    }

    // Stats: pick A / B / average per stat, then jitter -2..=+2.
    let mut stats = [0u8; STAT_COUNT];
    for i in 0..STAT_COUNT {
        let base = match rng.below(3) {
            0 => a.stats[i] as i32,
            1 => b.stats[i] as i32,
            _ => ((a.stats[i] as i32 + b.stats[i] as i32) as f64 / 2.0).round() as i32,
        };
        let jitter = rng.below(5) as i32 - 2;
        stats[i] = (base + jitter).clamp(0, 31) as u8;
    }

    // Stable presentation order.
    traits.sort_by_key(|t| t.id);
    Offspring {
        species_id,
        hybrid,
        traits,
        stats,
        mutated,
        seed,
    }
}
