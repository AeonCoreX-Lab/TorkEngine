//! Stress propagation: BFS distance-to-anchor for every node,
//! then load flows from far nodes toward anchors, splitting
//! evenly across neighbours that are one step closer to an
//! anchor. Bond stress is the load that flowed across it.

use crate::graph::{BondId, NodeId, Structure};
use std::collections::{BTreeMap, VecDeque};

#[derive(Clone, Copy, Debug)]
pub struct BondStress {
    pub bond: BondId,
    pub load_n: f32,
    pub strength_n: f32,
    /// load / strength; > 1 means the bond fails.
    pub ratio: f32,
}

pub struct StressResult {
    /// Distance (in bonds) to the nearest anchor; absent = no path.
    pub distance_to_anchor: BTreeMap<NodeId, u32>,
    pub bond_load_n: BTreeMap<BondId, f32>,
    /// Total load each node hands to its supports (own weight plus
    /// everything flowing through it).
    pub node_load_n: BTreeMap<NodeId, f32>,
}

/// Compute distances and load flow, ignoring `failed` bonds and
/// `removed` nodes (cascade iterations pass their failures in).
pub fn propagate(
    structure: &Structure,
    failed_bonds: &std::collections::BTreeSet<BondId>,
    removed_nodes: &std::collections::BTreeSet<NodeId>,
) -> StressResult {
    let adj = structure.adjacency();
    let alive = |id: NodeId| {
        structure.nodes.contains_key(&id) && !removed_nodes.contains(&id)
    };

    // BFS from all anchors simultaneously, sorted order.
    let mut distance: BTreeMap<NodeId, u32> = BTreeMap::new();
    let mut queue: VecDeque<NodeId> = VecDeque::new();
    for node in structure.nodes.values() {
        if node.anchored && alive(node.id) {
            distance.insert(node.id, 0);
            queue.push_back(node.id);
        }
    }
    while let Some(id) = queue.pop_front() {
        let d = distance[&id];
        for (neighbour, bond) in &adj[&id] {
            if failed_bonds.contains(bond) || !alive(*neighbour) {
                continue;
            }
            if !distance.contains_key(neighbour) {
                distance.insert(*neighbour, d + 1);
                queue.push_back(*neighbour);
            }
        }
    }

    // Load flow: process nodes farthest-from-anchor first (ties by
    // id, deterministic). Anchors absorb load. Unsupported nodes
    // (no distance) carry nothing — they are collapsing, handled
    // by the caller.
    let mut order: Vec<NodeId> = distance.keys().copied().collect();
    order.sort_by(|a, b| {
        distance[b]
            .cmp(&distance[a])
            .then_with(|| a.cmp(b))
    });
    let mut node_load: BTreeMap<NodeId, f32> = BTreeMap::new();
    for id in distance.keys() {
        node_load.insert(*id, structure.nodes[id].mass_kg * structure.gravity);
    }
    let mut bond_load: BTreeMap<BondId, f32> = BTreeMap::new();
    for id in order {
        let d = distance[&id];
        if d == 0 {
            continue; // anchor: ground takes it
        }
        let supports: Vec<(NodeId, BondId)> = adj[&id]
            .iter()
            .copied()
            .filter(|(n, bond)| {
                !failed_bonds.contains(bond)
                    && distance.get(n).map(|dn| *dn + 1 == d).unwrap_or(false)
            })
            .collect();
        if supports.is_empty() {
            continue;
        }
        let share = node_load[&id] / supports.len() as f32;
        for (neighbour, bond) in supports {
            *bond_load.entry(bond).or_insert(0.0) += share;
            *node_load.get_mut(&neighbour).unwrap() += share;
        }
    }

    StressResult {
        distance_to_anchor: distance,
        bond_load_n: bond_load,
        node_load_n: node_load,
    }
}
