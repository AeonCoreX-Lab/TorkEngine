//! Support graph storage. BTreeMap everywhere: iteration order is
//! sorted by id, which is what makes evaluation deterministic.

use std::collections::BTreeMap;

pub type NodeId = u32;
pub type BondId = u32;

#[derive(Clone, Copy, Debug)]
pub struct Node {
    pub id: NodeId,
    pub mass_kg: f32,
    /// World position (for callers/fracture; the load model itself
    /// is topological and does not use geometry).
    pub position: [f32; 3],
    /// Fixed to the ground: infinite support, never collapses.
    pub anchored: bool,
    /// Chunk this node belongs to (fracture/physics grouping).
    pub chunk: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Bond {
    pub id: BondId,
    pub a: NodeId,
    pub b: NodeId,
    /// Maximum load the bond can carry, newtons.
    pub strength_n: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Structure {
    pub nodes: BTreeMap<NodeId, Node>,
    pub bonds: BTreeMap<BondId, Bond>,
    next_bond: BondId,
    pub gravity: f32,
}

impl Structure {
    pub fn new() -> Self {
        Structure {
            gravity: 9.81,
            ..Default::default()
        }
    }

    pub fn add_node(&mut self, node: Node) {
        self.nodes.insert(node.id, node);
    }

    /// Add a bond; returns its id. Bonds to missing nodes are
    /// stored but ignored by evaluation until both ends exist.
    pub fn add_bond(&mut self, a: NodeId, b: NodeId, strength_n: f32) -> BondId {
        let id = self.next_bond;
        self.next_bond += 1;
        self.bonds.insert(
            id,
            Bond {
                id,
                a,
                b,
                strength_n,
            },
        );
        id
    }

    pub fn remove_node(&mut self, id: NodeId) -> bool {
        let existed = self.nodes.remove(&id).is_some();
        if existed {
            self.bonds.retain(|_, bond| bond.a != id && bond.b != id);
        }
        existed
    }

    pub fn remove_bond(&mut self, id: BondId) -> bool {
        self.bonds.remove(&id).is_some()
    }

    /// Adjacency: node -> sorted list of (neighbour, bond id).
    pub fn adjacency(&self) -> BTreeMap<NodeId, Vec<(NodeId, BondId)>> {
        let mut adj: BTreeMap<NodeId, Vec<(NodeId, BondId)>> = BTreeMap::new();
        for node in self.nodes.keys() {
            adj.insert(*node, Vec::new());
        }
        for bond in self.bonds.values() {
            if self.nodes.contains_key(&bond.a) && self.nodes.contains_key(&bond.b) {
                adj.get_mut(&bond.a).unwrap().push((bond.b, bond.id));
                adj.get_mut(&bond.b).unwrap().push((bond.a, bond.id));
            }
        }
        for list in adj.values_mut() {
            list.sort();
        }
        adj
    }

    pub fn total_mass_kg(&self) -> f32 {
        self.nodes.values().map(|n| n.mass_kg).sum()
    }
}
