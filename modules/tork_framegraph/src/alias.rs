//! Transient memory aliasing: resources whose live intervals do not
//! overlap may share one physical allocation.

use crate::resource::{Lifetime, ResourceDesc};

/// Live interval of one resource in scheduled-pass indices,
/// inclusive on both ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveInterval {
    pub first: usize,
    pub last: usize,
}

impl LiveInterval {
    pub fn overlaps(&self, other: &LiveInterval) -> bool {
        self.first <= other.last && other.first <= self.last
    }
}

/// One physical allocation backing one or more virtual resources.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Allocation {
    pub bytes: u64,
    pub resources: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AliasPlan {
    pub allocations: Vec<Allocation>,
    /// Sum of transient resource sizes with no aliasing.
    pub naive_bytes: u64,
    /// Sum of physical allocation sizes after aliasing.
    pub aliased_bytes: u64,
}

impl AliasPlan {
    pub fn saved_bytes(&self) -> u64 {
        self.naive_bytes.saturating_sub(self.aliased_bytes)
    }
}

/// Greedy first-fit: largest transient first, reuse the first
/// allocation whose current occupants are all dead by the time this
/// resource is born (and which is big enough). History and imported
/// resources are excluded — their storage is not ours to reuse.
pub fn plan_aliasing(
    resources: &[ResourceDesc],
    intervals: &[Option<LiveInterval>],
) -> AliasPlan {
    let mut order: Vec<usize> = resources
        .iter()
        .enumerate()
        .filter(|(i, r)| r.lifetime == Lifetime::Transient && intervals[*i].is_some())
        .map(|(i, _)| i)
        .collect();
    // Largest first packs best; name breaks ties deterministically.
    order.sort_by(|&a, &b| {
        resources[b]
            .bytes
            .cmp(&resources[a].bytes)
            .then_with(|| resources[a].name.cmp(&resources[b].name))
    });

    let mut plan = AliasPlan::default();
    let mut occupants: Vec<Vec<usize>> = Vec::new();
    for i in order {
        plan.naive_bytes += resources[i].bytes;
        let interval = intervals[i].unwrap();
        let slot = occupants.iter().enumerate().position(|(s, occ)| {
            plan.allocations[s].bytes >= resources[i].bytes
                && occ.iter().all(|&j| {
                    resources[j].kind == resources[i].kind
                        && !intervals[j].unwrap().overlaps(&interval)
                })
        });
        match slot {
            Some(s) => {
                occupants[s].push(i);
                plan.allocations[s].resources.push(resources[i].name.clone());
            }
            None => {
                occupants.push(vec![i]);
                plan.allocations.push(Allocation {
                    bytes: resources[i].bytes,
                    resources: vec![resources[i].name.clone()],
                });
            }
        }
    }
    plan.aliased_bytes = plan.allocations.iter().map(|a| a.bytes).sum();
    plan
}
