//! Predator/prey food-chain simulation.
//!
//! Each species grows logistically toward its carrying capacity
//! (`dN = r·N·(1 − N/K)`), predators kill prey through a Holling
//! type-II functional response (`kills = a·P·N / (1 + a·h·N)`), and
//! the player (or an NPC hunting economy) applies harvest pressure as
//! a per-day fraction of the standing population.
//!
//! Overhunting is a first-class outcome, not an accident: below the
//! Allee threshold (default 10% of capacity) a population can no
//! longer find mates / defend itself and growth turns negative even
//! without further hunting; below half an individual it is extinct
//! and stays extinct until [`Ecosystem::reintroduce`] is called.
//! That is the RDR2-style "you hunted this valley empty" loop.

use crate::clamp_f64;
use std::collections::BTreeMap;

pub type SpeciesId = u32;

/// Health of a population relative to its carrying capacity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopulationStatus {
    /// >= 70% of capacity.
    Thriving,
    /// 35–70% of capacity.
    Stable,
    /// 10–35% of capacity: visibly thinned by hunting/predation.
    Depleted,
    /// Below the Allee threshold but not yet extinct.
    Critical,
    /// Zero individuals; only reintroduction brings it back.
    Extinct,
}

/// Static species definition plus its live population.
#[derive(Debug, Clone)]
pub struct Species {
    pub id: SpeciesId,
    pub name: String,
    /// Carrying capacity K (individuals the habitat supports).
    pub carrying_capacity: f64,
    /// Intrinsic per-day growth rate r (0 for pure predators that
    /// only grow by eating; see conversion efficiency on links).
    pub growth_rate: f64,
    /// Current population (fractional: this is a density model, the
    /// spawner rounds when materialising individuals).
    pub population: f64,
    /// Per-day background mortality fraction (age, disease).
    pub mortality_rate: f64,
    /// Fraction of K below which the Allee effect bites.
    pub allee_fraction: f64,
    /// Per-day harvest fraction applied by hunting (0 = unhunted).
    pub harvest_rate: f64,
}

impl Species {
    /// A herbivore / prey species: logistic growth, low mortality.
    pub fn prey(
        id: SpeciesId,
        name: &str,
        carrying_capacity: f64,
        growth_rate: f64,
        population: f64,
    ) -> Self {
        Species {
            id,
            name: name.to_string(),
            carrying_capacity: carrying_capacity.max(1.0),
            growth_rate: growth_rate.max(0.0),
            population: population.max(0.0),
            mortality_rate: 0.001,
            allee_fraction: 0.10,
            harvest_rate: 0.0,
        }
    }

    /// A predator: no intrinsic growth (it grows by converting kills),
    /// higher background mortality.
    pub fn predator(
        id: SpeciesId,
        name: &str,
        carrying_capacity: f64,
        growth_rate: f64,
        population: f64,
        mortality_rate: f64,
    ) -> Self {
        Species {
            id,
            name: name.to_string(),
            carrying_capacity: carrying_capacity.max(1.0),
            growth_rate: growth_rate.max(0.0),
            population: population.max(0.0),
            mortality_rate: mortality_rate.max(0.0),
            allee_fraction: 0.10,
            harvest_rate: 0.0,
        }
    }

    pub fn fraction_of_capacity(&self) -> f64 {
        if self.carrying_capacity <= 0.0 {
            0.0
        } else {
            self.population / self.carrying_capacity
        }
    }

    pub fn status(&self) -> PopulationStatus {
        if self.population < 0.5 {
            PopulationStatus::Extinct
        } else {
            let f = self.fraction_of_capacity();
            if f < self.allee_fraction {
                PopulationStatus::Critical
            } else if f < 0.35 {
                PopulationStatus::Depleted
            } else if f < 0.70 {
                PopulationStatus::Stable
            } else {
                PopulationStatus::Thriving
            }
        }
    }
}

/// One predator -> prey edge of the food web.
#[derive(Debug, Clone, Copy)]
pub struct PredationLink {
    pub predator: SpeciesId,
    pub prey: SpeciesId,
    /// Attack rate `a` (encounters per predator per prey per day).
    pub attack_rate: f64,
    /// Handling time `h` in days per kill (saturates the response).
    pub handling_time: f64,
    /// Fraction of a kill converted into predator population growth.
    pub conversion_efficiency: f64,
}

impl PredationLink {
    pub fn new(
        predator: SpeciesId,
        prey: SpeciesId,
        attack_rate: f64,
        handling_time: f64,
        conversion_efficiency: f64,
    ) -> Self {
        PredationLink {
            predator,
            prey,
            attack_rate: attack_rate.max(0.0),
            handling_time: handling_time.max(0.0),
            conversion_efficiency: clamp_f64(conversion_efficiency, 0.0, 1.0),
        }
    }
}

/// What happened during one [`Ecosystem::step`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StepReport {
    pub births: f64,
    pub natural_deaths: f64,
    pub predation_deaths: f64,
    pub harvested: f64,
    /// Species that crossed into extinction during this step.
    pub newly_extinct: Vec<SpeciesId>,
    /// Species at Depleted or worse after this step.
    pub depleted: Vec<SpeciesId>,
}

/// The whole food web. Species are keyed by id in a `BTreeMap` so
/// iteration order (and therefore results) is deterministic.
#[derive(Debug, Default)]
pub struct Ecosystem {
    species: BTreeMap<SpeciesId, Species>,
    links: Vec<PredationLink>,
    /// Total game days simulated.
    pub days_elapsed: f64,
}

impl Ecosystem {
    pub fn new() -> Self {
        Ecosystem::default()
    }

    pub fn add_species(&mut self, species: Species) {
        self.species.insert(species.id, species);
    }

    pub fn add_link(&mut self, link: PredationLink) {
        self.links.push(link);
    }

    pub fn species(&self, id: SpeciesId) -> Option<&Species> {
        self.species.get(&id)
    }

    pub fn population(&self, id: SpeciesId) -> f64 {
        self.species.get(&id).map(|s| s.population).unwrap_or(0.0)
    }

    pub fn status(&self, id: SpeciesId) -> PopulationStatus {
        self.species
            .get(&id)
            .map(|s| s.status())
            .unwrap_or(PopulationStatus::Extinct)
    }

    pub fn species_count(&self) -> usize {
        self.species.len()
    }

    /// Set hunting pressure: fraction of the standing population
    /// removed per day. Sustained values above the growth rate drive
    /// the population through Depleted/Critical into extinction.
    pub fn set_harvest_rate(&mut self, id: SpeciesId, fraction_per_day: f64) {
        if let Some(s) = self.species.get_mut(&id) {
            s.harvest_rate = clamp_f64(fraction_per_day, 0.0, 1.0);
        }
    }

    /// Remove a fixed number of individuals immediately (the player
    /// just shot three deer). Returns how many were actually taken.
    pub fn harvest_individuals(&mut self, id: SpeciesId, count: f64) -> f64 {
        if let Some(s) = self.species.get_mut(&id) {
            let taken = count.max(0.0).min(s.population);
            s.population -= taken;
            if s.population < 0.5 {
                s.population = 0.0;
            }
            taken
        } else {
            0.0
        }
    }

    /// Reintroduce an extinct (or any) species: conservation quest,
    /// migration influx, restocking. The only way back from zero.
    pub fn reintroduce(&mut self, id: SpeciesId, count: f64) {
        if let Some(s) = self.species.get_mut(&id) {
            s.population = (s.population + count.max(0.0)).min(s.carrying_capacity);
        }
    }

    /// Advance the simulation by `dt_days` game days. Internally
    /// sub-stepped at <= 1 day so large offline jumps stay stable.
    pub fn step(&mut self, dt_days: f64) -> StepReport {
        let mut report = StepReport::default();
        let total = clamp_f64(dt_days, 0.0, 3650.0);
        if total == 0.0 {
            return report;
        }
        let was_alive: Vec<SpeciesId> = self
            .species
            .values()
            .filter(|s| s.population >= 0.5)
            .map(|s| s.id)
            .collect();
        let mut remaining = total;
        while remaining > 0.0 {
            let dt = remaining.min(1.0);
            self.step_inner(dt, &mut report);
            remaining -= dt;
        }
        self.days_elapsed += total;
        for id in was_alive {
            if self.population(id) < 0.5 {
                report.newly_extinct.push(id);
            }
        }
        report.depleted = self
            .species
            .values()
            .filter(|s| {
                matches!(
                    s.status(),
                    PopulationStatus::Depleted
                        | PopulationStatus::Critical
                        | PopulationStatus::Extinct
                )
            })
            .map(|s| s.id)
            .collect();
        report
    }

    fn step_inner(&mut self, dt: f64, report: &mut StepReport) {
        // 1) Predation first, computed from a snapshot so link order
        //    cannot create or destroy prey within the sub-step.
        let snapshot: BTreeMap<SpeciesId, f64> =
            self.species.iter().map(|(id, s)| (*id, s.population)).collect();
        let mut prey_killed: BTreeMap<SpeciesId, f64> = BTreeMap::new();
        let mut predator_gain: BTreeMap<SpeciesId, f64> = BTreeMap::new();
        for link in &self.links {
            let predators = snapshot.get(&link.predator).copied().unwrap_or(0.0);
            let prey = snapshot.get(&link.prey).copied().unwrap_or(0.0);
            if predators <= 0.0 || prey <= 0.0 {
                continue;
            }
            let kills = link.attack_rate * predators * prey
                / (1.0 + link.attack_rate * link.handling_time * prey)
                * dt;
            let already = prey_killed.get(&link.prey).copied().unwrap_or(0.0);
            let kills = kills.min((prey - already).max(0.0));
            *prey_killed.entry(link.prey).or_insert(0.0) += kills;
            *predator_gain.entry(link.predator).or_insert(0.0) +=
                kills * link.conversion_efficiency;
            report.predation_deaths += kills;
        }

        // 2) Growth, mortality, harvest per species.
        for s in self.species.values_mut() {
            if s.population <= 0.0 {
                continue;
            }
            let n = s.population;
            let frac = n / s.carrying_capacity;
            // Logistic growth, flipped negative below the Allee point.
            let growth = if frac < s.allee_fraction {
                -s.growth_rate.max(0.005) * n * (1.0 - frac / s.allee_fraction.max(1e-9))
            } else {
                s.growth_rate * n * (1.0 - frac)
            } * dt;
            if growth > 0.0 {
                report.births += growth;
            } else {
                report.natural_deaths += -growth;
            }
            let mortality = s.mortality_rate * n * dt;
            let harvested = s.harvest_rate * n * dt;
            report.natural_deaths += mortality;
            report.harvested += harvested;
            let killed = prey_killed.get(&s.id).copied().unwrap_or(0.0);
            let gained = predator_gain.get(&s.id).copied().unwrap_or(0.0);
            // Predators also respect their own carrying capacity.
            let gained = gained.min((s.carrying_capacity - n).max(0.0));
            s.population = n + growth - mortality - harvested - killed + gained;
            if s.population < 0.5 {
                s.population = 0.0;
            }
        }
    }

    /// Spawn-density hint for the world streamer: how many individuals
    /// of `id` to materialise in a region holding `region_fraction`
    /// of the habitat. Zero when extinct/depleted below visibility.
    pub fn spawn_count(&self, id: SpeciesId, region_fraction: f64) -> u32 {
        let pop = self.population(id);
        (pop * clamp_f64(region_fraction, 0.0, 1.0)).floor() as u32
    }
}
