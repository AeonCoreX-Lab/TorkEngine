//! Crowd LOD tiers, distance selection with hysteresis, and
//! budget-driven downgrading.

/// Rendering tier for one crowd agent, cheapest last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CrowdLod {
    /// Full skinned skeleton.
    FullSkeleton,
    /// Vertex animation texture playback.
    Vat,
    /// Camera-facing impostor billboard.
    Impostor,
    /// Not drawn.
    Culled,
}

impl CrowdLod {
    /// Relative per-agent frame cost in arbitrary budget units.
    /// These are planning numbers for the allocator, not measured
    /// GPU timings; tune per platform.
    pub fn cost(self) -> u32 {
        match self {
            CrowdLod::FullSkeleton => 100,
            CrowdLod::Vat => 25,
            CrowdLod::Impostor => 6,
            CrowdLod::Culled => 0,
        }
    }

    /// Next cheaper tier, or `None` at `Culled`.
    pub fn downgrade(self) -> Option<CrowdLod> {
        match self {
            CrowdLod::FullSkeleton => Some(CrowdLod::Vat),
            CrowdLod::Vat => Some(CrowdLod::Impostor),
            CrowdLod::Impostor => Some(CrowdLod::Culled),
            CrowdLod::Culled => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct LodThresholds {
    /// Full skeleton up to this distance, metres.
    pub full_max_m: f32,
    /// VAT up to this distance, metres.
    pub vat_max_m: f32,
    /// Impostor up to this distance; beyond it, culled.
    pub impostor_max_m: f32,
    /// Dead band around each boundary to stop tier flicker.
    pub hysteresis_m: f32,
}

impl Default for LodThresholds {
    fn default() -> Self {
        LodThresholds {
            full_max_m: 15.0,
            vat_max_m: 60.0,
            impostor_max_m: 180.0,
            hysteresis_m: 2.0,
        }
    }
}

impl LodThresholds {
    /// Tier for a distance, ignoring hysteresis.
    pub fn select_raw(&self, distance_m: f32) -> CrowdLod {
        if distance_m <= self.full_max_m {
            CrowdLod::FullSkeleton
        } else if distance_m <= self.vat_max_m {
            CrowdLod::Vat
        } else if distance_m <= self.impostor_max_m {
            CrowdLod::Impostor
        } else {
            CrowdLod::Culled
        }
    }

    fn boundary(&self, lod: CrowdLod) -> f32 {
        match lod {
            CrowdLod::FullSkeleton => self.full_max_m,
            CrowdLod::Vat => self.vat_max_m,
            CrowdLod::Impostor => self.impostor_max_m,
            CrowdLod::Culled => f32::INFINITY,
        }
    }
}

/// Stateful per-agent switcher: a tier change only happens once
/// the distance has crossed the boundary by the hysteresis margin,
/// so an agent hovering at a boundary does not flicker tiers.
#[derive(Clone, Copy, Debug)]
pub struct LodSwitcher {
    pub thresholds: LodThresholds,
    current: CrowdLod,
}

impl LodSwitcher {
    pub fn new(thresholds: LodThresholds, initial_distance_m: f32) -> LodSwitcher {
        LodSwitcher {
            current: thresholds.select_raw(initial_distance_m),
            thresholds,
        }
    }

    pub fn current(&self) -> CrowdLod {
        self.current
    }

    pub fn update(&mut self, distance_m: f32) -> CrowdLod {
        let raw = self.thresholds.select_raw(distance_m);
        if raw == self.current {
            return self.current;
        }
        let h = self.thresholds.hysteresis_m;
        let switch = if raw > self.current {
            // Moving to a cheaper tier: must be clearly past the
            // current tier's outer boundary.
            distance_m > self.thresholds.boundary(self.current) + h
        } else {
            // Moving to a richer tier: must be clearly inside the
            // target tier's outer boundary.
            distance_m < self.thresholds.boundary(raw) - h
        };
        if switch {
            self.current = raw;
        }
        self.current
    }
}

/// Assign tiers to `(agent_id, distance_m)` pairs under a total
/// cost budget. Nearest agents get their distance-preferred tier
/// first; when the budget runs out, remaining (farther) agents are
/// downgraded tier by tier until they fit. `Culled` costs nothing,
/// so every agent always gets an assignment. The result is in the
/// same order as the input.
pub fn assign_budget(
    agents: &[(u32, f32)],
    thresholds: &LodThresholds,
    budget_cost: u32,
) -> Vec<(u32, CrowdLod)> {
    let mut order: Vec<usize> = (0..agents.len()).collect();
    order.sort_by(|&a, &b| {
        agents[a]
            .1
            .partial_cmp(&agents[b].1)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut result: Vec<(u32, CrowdLod)> =
        agents.iter().map(|&(id, _)| (id, CrowdLod::Culled)).collect();
    let mut remaining = budget_cost;
    for idx in order {
        let (id, distance) = agents[idx];
        let mut lod = thresholds.select_raw(distance);
        while lod.cost() > remaining {
            match lod.downgrade() {
                Some(next) => lod = next,
                None => break,
            }
        }
        remaining -= lod.cost();
        result[idx] = (id, lod);
    }
    result
}
