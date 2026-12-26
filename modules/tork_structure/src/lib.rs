//! tork_structure — structural integrity / collapse detection.
//!
//! A building (or bridge, tower, stack) is a support graph: nodes
//! carry mass, bonds between nodes carry load up to a strength,
//! anchored nodes are fixed to the ground. Evaluation propagates
//! each node's weight down the graph toward anchors along
//! shortest support paths, splitting load across equally-short
//! routes; bonds whose carried load exceeds their strength fail,
//! load redistributes, and the cascade repeats until stable.
//! Nodes with no path to an anchor are unsupported and collapse.
//! Everything is processed in sorted id order, so results are
//! deterministic run to run.
//!
//! The output hook is `Report::failing_chunks`: the sorted set of
//! chunk ids that lost support or a bond, for the fracture module
//! / Jolt physics to turn into dynamic debris. This module sits
//! above/alongside the default Jolt physics — it decides *what*
//! breaks, Jolt simulates the falling pieces. It never replaces
//! the default physics backend.
//!
//! Honest limits: this is a graph load model, not finite-element
//! analysis — no bending moments, torsion, buckling, or material
//! fatigue; load splits evenly across equal-length support paths
//! regardless of geometry/stiffness; dynamics (impact loads from
//! falling chunks) are not fed back in. Good for game collapse,
//! not engineering sign-off.

pub mod collapse;
pub mod graph;
pub mod stress;

pub use collapse::{evaluate, Report};
pub use graph::{Bond, Node, NodeId, Structure};
pub use stress::BondStress;
