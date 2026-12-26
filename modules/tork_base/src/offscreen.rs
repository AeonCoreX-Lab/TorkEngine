//! Off-screen abstract production simulation.
//!
//! When a base is unloaded (player far away / offline), running the
//! full job board is wasteful and usually impossible. Instead each
//! facility is a rate equation: consume input item, produce output
//! item, scaled by assigned workers, power availability and input
//! stock. [`simulate_offline`] integrates that over the elapsed time
//! in sub-steps, capped so a month offline does not mint a month of
//! goods. Inventory can never go negative; starved facilities report
//! themselves as bottlenecks so the UI can say *why* production
//! stalled.

use crate::clamp_f64;
use std::collections::BTreeMap;

pub type ItemId = u32;
pub type FacilityId = u32;

/// Default cap on credited offline time (hours).
pub const DEFAULT_OFFLINE_CAP_HOURS: f64 = 72.0;

#[derive(Debug, Clone)]
pub struct Facility {
    pub id: FacilityId,
    pub name: String,
    /// (item, units per hour at full staffing); `None` = source
    /// facility (farm, mine) that only produces.
    pub input: Option<(ItemId, f64)>,
    /// (item, units per hour at full staffing).
    pub output: (ItemId, f64),
    /// Workers needed for full rate.
    pub workers_required: u32,
    pub workers_assigned: u32,
    /// Power draw at full rate (0 = unpowered facility).
    pub power_required: f64,
}

impl Facility {
    pub fn new(
        id: FacilityId,
        name: &str,
        input: Option<(ItemId, f64)>,
        output: (ItemId, f64),
        workers_required: u32,
    ) -> Facility {
        Facility {
            id,
            name: name.to_string(),
            input,
            output,
            workers_required,
            workers_assigned: workers_required,
            power_required: 0.0,
        }
    }

    /// Staffing fraction 0..1 (overstaffing does not help).
    pub fn staffing(&self) -> f64 {
        if self.workers_required == 0 {
            1.0
        } else {
            clamp_f64(
                self.workers_assigned as f64 / self.workers_required as f64,
                0.0,
                1.0,
            )
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct OfflineReport {
    /// Hours actually credited (after the cap).
    pub credited_hours: f64,
    /// True when elapsed time exceeded the cap.
    pub capped: bool,
    /// Item -> units produced over the period.
    pub produced: BTreeMap<ItemId, f64>,
    /// Item -> units consumed (inputs + worker food upkeep).
    pub consumed: BTreeMap<ItemId, f64>,
    /// Facilities that ran below full rate from input starvation.
    pub starved_facilities: Vec<FacilityId>,
    /// Facilities that ran below full rate from power shortage.
    pub power_limited_facilities: Vec<FacilityId>,
    /// Facility -> average utilisation 0..1 over the period.
    pub utilisation: BTreeMap<FacilityId, f64>,
}

/// Simulate an unloaded base.
///
/// - `elapsed_hours`: real/game hours since unload.
/// - `cap_hours`: maximum credited hours (anti-minting cap).
/// - `power_available`: total power the base generates.
/// - `food_item` / `food_per_worker_hour`: worker upkeep; if food
///   runs out, staffing effectiveness halves (hungry workers).
/// - `inventory`: mutated in place; never goes negative.
#[allow(clippy::too_many_arguments)]
pub fn simulate_offline(
    facilities: &[Facility],
    inventory: &mut BTreeMap<ItemId, f64>,
    elapsed_hours: f64,
    cap_hours: f64,
    power_available: f64,
    food_item: Option<ItemId>,
    food_per_worker_hour: f64,
) -> OfflineReport {
    let mut report = OfflineReport::default();
    let elapsed = clamp_f64(elapsed_hours, 0.0, 24.0 * 365.0);
    let cap = if cap_hours > 0.0 {
        cap_hours
    } else {
        DEFAULT_OFFLINE_CAP_HOURS
    };
    let credited = elapsed.min(cap);
    report.credited_hours = credited;
    report.capped = elapsed > cap;
    if credited == 0.0 || facilities.is_empty() {
        for f in facilities {
            report.utilisation.insert(f.id, 0.0);
        }
        return report;
    }

    // Power is shared proportionally when demand exceeds supply.
    let power_demand: f64 = facilities
        .iter()
        .map(|f| f.power_required.max(0.0) * f.staffing())
        .sum();
    let power_factor = if power_demand <= 0.0 {
        1.0
    } else {
        clamp_f64(power_available.max(0.0) / power_demand, 0.0, 1.0)
    };

    let total_workers: u32 = facilities.iter().map(|f| f.workers_assigned).sum();
    let mut utilisation_sum: BTreeMap<FacilityId, f64> =
        facilities.iter().map(|f| (f.id, 0.0)).collect();

    // Sub-step hourly (or finer for short periods) so input
    // starvation and food exhaustion bite at the right time and
    // chained facilities (mine -> smelter) can feed each other.
    let steps = (credited.ceil() as u64).clamp(1, 24 * 31);
    let dt = credited / steps as f64;
    for _ in 0..steps {
        // Worker food upkeep for this sub-step.
        let mut food_factor = 1.0;
        if let Some(food) = food_item {
            let need = total_workers as f64 * food_per_worker_hour.max(0.0) * dt;
            if need > 0.0 {
                let have = inventory.get(&food).copied().unwrap_or(0.0);
                let eaten = need.min(have);
                if eaten > 0.0 {
                    *inventory.entry(food).or_insert(0.0) -= eaten;
                    *report.consumed.entry(food).or_insert(0.0) += eaten;
                }
                if eaten < need {
                    food_factor = 0.5;
                }
            }
        }

        for f in facilities {
            let staffing = f.staffing();
            let mut factor = staffing * food_factor;
            if f.power_required > 0.0 && power_factor < 1.0 {
                factor *= power_factor;
                if !report.power_limited_facilities.contains(&f.id) {
                    report.power_limited_facilities.push(f.id);
                }
            }
            // Input limiting: cannot consume what is not in stock.
            if let Some((item, rate)) = f.input {
                let want = rate.max(0.0) * factor * dt;
                if want > 0.0 {
                    let have = inventory.get(&item).copied().unwrap_or(0.0);
                    if have < want {
                        factor *= have / want;
                        if !report.starved_facilities.contains(&f.id) {
                            report.starved_facilities.push(f.id);
                        }
                    }
                }
            }
            if factor <= 0.0 {
                continue;
            }
            if let Some((item, rate)) = f.input {
                let used = rate.max(0.0) * factor * dt;
                if used > 0.0 {
                    let entry = inventory.entry(item).or_insert(0.0);
                    *entry = (*entry - used).max(0.0);
                    *report.consumed.entry(item).or_insert(0.0) += used;
                }
            }
            let (out_item, out_rate) = f.output;
            let made = out_rate.max(0.0) * factor * dt;
            if made > 0.0 {
                *inventory.entry(out_item).or_insert(0.0) += made;
                *report.produced.entry(out_item).or_insert(0.0) += made;
            }
            *utilisation_sum.entry(f.id).or_insert(0.0) += factor * dt;
        }
    }

    for f in facilities {
        let u = utilisation_sum.get(&f.id).copied().unwrap_or(0.0) / credited;
        report.utilisation.insert(f.id, clamp_f64(u, 0.0, 1.0));
    }
    report.starved_facilities.sort_unstable();
    report.power_limited_facilities.sort_unstable();
    report
}
