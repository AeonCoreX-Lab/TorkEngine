//! Support-graph collapse with an indestructible apple core.
//!
//! Parts rest on other parts (`Part::supports`) or on the ground.
//! A part stands while it is not destroyed, its structural layer
//! is intact, and at least one support chain reaches the ground
//! or a core node through load-bearing parts. [`Building::collapse`]
//! finds every part that lost that chain, marks it collapsed, and
//! repeats until stable — a falling floor takes the floor above
//! with it in the same call.
//!
//! Core nodes are exempt from both damage and collapse and count
//! as support roots, which is the whole "apple-core" contract:
//! strip every wall and floor off a building and the core spine
//! still stands, still bears load, still gives cover and a
//! vertical route. The map never fully flattens.
//!
//! Storage is a `BTreeMap` and every report is sorted, so
//! collapse results are deterministic and replication-friendly.

use crate::part::{DamageKind, DamageOutcome, Part};
use std::collections::{BTreeMap, BTreeSet};

/// Outcome of one collapse evaluation. All id lists sorted.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CollapseReport {
    /// Parts that fell in this evaluation (newly collapsed).
    pub collapsed: Vec<u32>,
    /// Parts still standing after the evaluation.
    pub standing: Vec<u32>,
    /// Core nodes still standing — by construction, all of them.
    pub core_standing: Vec<u32>,
}

impl CollapseReport {
    pub fn anything_fell(&self) -> bool {
        !self.collapsed.is_empty()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Building {
    parts: BTreeMap<u32, Part>,
}

impl Building {
    pub fn new() -> Self {
        Self::default()
    }

    /// Insert a part; replaces any part with the same id.
    pub fn add_part(&mut self, part: Part) {
        self.parts.insert(part.id, part);
    }

    pub fn part(&self, id: u32) -> Option<&Part> {
        self.parts.get(&id)
    }

    pub fn parts(&self) -> impl Iterator<Item = &Part> {
        self.parts.values()
    }

    pub fn len(&self) -> usize {
        self.parts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    pub fn core_ids(&self) -> Vec<u32> {
        self.parts
            .values()
            .filter(|p| p.core)
            .map(|p| p.id)
            .collect()
    }

    /// Damage one part. Does not evaluate collapse — call
    /// [`Building::collapse`] afterwards (or use
    /// [`Building::damage_and_collapse`]).
    pub fn apply_damage(
        &mut self,
        id: u32,
        amount: f32,
        kind: DamageKind,
    ) -> Option<DamageOutcome> {
        self.parts
            .get_mut(&id)
            .map(|p| p.apply_damage(amount, kind))
    }

    /// The set of parts with a live support chain to ground/core.
    fn supported(&self) -> BTreeSet<u32> {
        let mut supported: BTreeSet<u32> = BTreeSet::new();
        loop {
            let mut grew = false;
            for part in self.parts.values() {
                if supported.contains(&part.id) || part.is_destroyed() {
                    continue;
                }
                // Structural layer gone = cannot stand even if a
                // cosmetic layer somehow remains.
                if !part.is_load_bearing() {
                    continue;
                }
                let rooted = part.core
                    || part.grounded
                    || part.supports.iter().any(|s| {
                        supported.contains(s)
                            && self
                                .parts
                                .get(s)
                                .map(|p| p.is_load_bearing())
                                .unwrap_or(false)
                    });
                if rooted {
                    supported.insert(part.id);
                    grew = true;
                }
            }
            if !grew {
                break;
            }
        }
        supported
    }

    /// Evaluate collapse: every non-core part without support (or
    /// without an intact structural layer) falls, cascading until
    /// stable. Already-destroyed parts are left as-is and are not
    /// re-reported. Core nodes never fall.
    pub fn collapse(&mut self) -> CollapseReport {
        let mut report = CollapseReport::default();
        loop {
            let supported = self.supported();
            let falling: Vec<u32> = self
                .parts
                .values()
                .filter(|p| {
                    !p.core
                        && !p.collapsed
                        && !p.is_destroyed()
                        && !supported.contains(&p.id)
                })
                .map(|p| p.id)
                .collect();
            if falling.is_empty() {
                break;
            }
            for id in &falling {
                if let Some(p) = self.parts.get_mut(id) {
                    p.collapsed = true;
                }
            }
            report.collapsed.extend(falling);
        }
        report.collapsed.sort_unstable();
        report.standing = self
            .parts
            .values()
            .filter(|p| !p.is_destroyed())
            .map(|p| p.id)
            .collect();
        report.core_standing = self
            .parts
            .values()
            .filter(|p| p.core && !p.is_destroyed())
            .map(|p| p.id)
            .collect();
        report
    }

    /// Damage one part and immediately evaluate collapse — the
    /// normal gameplay path for an explosion or vehicle impact.
    pub fn damage_and_collapse(
        &mut self,
        id: u32,
        amount: f32,
        kind: DamageKind,
    ) -> (Option<DamageOutcome>, CollapseReport) {
        let outcome = self.apply_damage(id, amount, kind);
        let report = self.collapse();
        (outcome, report)
    }

    /// Fraction of non-core parts still standing (1.0 pristine,
    /// 0.0 fully stripped to the core). Buildings with no non-core
    /// parts read 1.0.
    pub fn integrity(&self) -> f32 {
        let non_core: Vec<&Part> = self.parts.values().filter(|p| !p.core).collect();
        if non_core.is_empty() {
            return 1.0;
        }
        let standing = non_core.iter().filter(|p| !p.is_destroyed()).count();
        standing as f32 / non_core.len() as f32
    }
}
