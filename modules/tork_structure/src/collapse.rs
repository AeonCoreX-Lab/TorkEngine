//! Collapse evaluation: iterate stress propagation, failing the
//! single most-overloaded bond each round (highest load/strength
//! ratio, ties by bond id — deterministic), until no bond is
//! overloaded. Nodes left without a path to an anchor are
//! unsupported. The report's `failing_chunks` is the hook list
//! for fracture/physics.

use crate::graph::{BondId, NodeId, Structure};
use crate::stress::{propagate, BondStress};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Default)]
pub struct Report {
    /// True when nothing failed and every node is supported.
    pub stable: bool,
    /// Bonds that failed during the cascade, in failure order.
    pub failed_bonds: Vec<BondId>,
    /// Nodes with no path to an anchor in the final state,
    /// sorted by id.
    pub unsupported_nodes: Vec<NodeId>,
    /// Sorted unique chunk ids that lost a bond or support —
    /// hand these to fracture/Jolt to spawn dynamic debris.
    pub failing_chunks: Vec<u32>,
    /// Final stress per surviving bond, sorted by bond id.
    pub bond_stress: Vec<BondStress>,
    /// Cascade rounds performed.
    pub rounds: u32,
}

/// Evaluate without mutating the structure.
pub fn evaluate(structure: &Structure) -> Report {
    let mut failed: BTreeSet<BondId> = BTreeSet::new();
    let mut failed_order: Vec<BondId> = Vec::new();
    let mut rounds = 0u32;

    let final_result = loop {
        rounds += 1;
        let result = propagate(structure, &failed, &BTreeSet::new());
        // Most overloaded surviving bond, deterministic tie-break.
        let mut worst: Option<(BondId, f32)> = None;
        for (bond_id, load) in &result.bond_load_n {
            if failed.contains(bond_id) {
                continue;
            }
            let strength = structure.bonds[bond_id].strength_n;
            let ratio = if strength > 0.0 {
                load / strength
            } else {
                f32::INFINITY
            };
            if ratio > 1.0 {
                let better = match worst {
                    None => true,
                    Some((wid, wratio)) => {
                        ratio > wratio || (ratio == wratio && *bond_id < wid)
                    }
                };
                if better {
                    worst = Some((*bond_id, ratio));
                }
            }
        }
        match worst {
            Some((bond_id, _)) => {
                failed.insert(bond_id);
                failed_order.push(bond_id);
                // Safety bound: each round fails one bond, so this
                // terminates; the guard only trips on logic bugs.
                if rounds as usize > structure.bonds.len() + 1 {
                    break result;
                }
            }
            None => break result,
        }
    };

    let unsupported_nodes: Vec<NodeId> = structure
        .nodes
        .values()
        .filter(|n| !n.anchored && !final_result.distance_to_anchor.contains_key(&n.id))
        .map(|n| n.id)
        .collect();

    let mut chunks: BTreeSet<u32> = BTreeSet::new();
    for node_id in &unsupported_nodes {
        chunks.insert(structure.nodes[node_id].chunk);
    }
    for bond_id in &failed_order {
        let bond = &structure.bonds[bond_id];
        if let Some(n) = structure.nodes.get(&bond.a) {
            chunks.insert(n.chunk);
        }
        if let Some(n) = structure.nodes.get(&bond.b) {
            chunks.insert(n.chunk);
        }
    }

    let bond_stress = final_result
        .bond_load_n
        .iter()
        .filter(|(id, _)| !failed.contains(id))
        .map(|(id, load)| {
            let strength = structure.bonds[id].strength_n;
            BondStress {
                bond: *id,
                load_n: *load,
                strength_n: strength,
                ratio: if strength > 0.0 { load / strength } else { 0.0 },
            }
        })
        .collect();

    Report {
        stable: failed_order.is_empty() && unsupported_nodes.is_empty(),
        failed_bonds: failed_order,
        unsupported_nodes,
        failing_chunks: chunks.into_iter().collect(),
        bond_stress,
        rounds,
    }
}

impl Structure {
    /// Evaluate, then actually remove failed bonds and unsupported
    /// nodes (the collapse happens). Returns the report describing
    /// what was removed, for fracture/physics spawning.
    pub fn apply_collapse(&mut self) -> Report {
        let report = evaluate(self);
        for bond_id in &report.failed_bonds {
            self.remove_bond(*bond_id);
        }
        for node_id in &report.unsupported_nodes {
            self.remove_node(*node_id);
        }
        report
    }
}
