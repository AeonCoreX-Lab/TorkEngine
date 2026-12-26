//! tork_wanted — witness / wanted AI.
//!
//! Own Rust implementation, zero external dependencies, ground
//! plane is `[f32; 2]` (x, z):
//! - `witness`: a witness who perceives an event does not report
//!   instantly — report delay grows with distance and poor
//!   visibility. What they remember is a `Description` (vehicle,
//!   clothing, masked) whose confidence decays over time and which
//!   can be scored against a suspect.
//! - `wanted`: heat-driven wanted level 0..=5 with escalation
//!   thresholds and decay once the suspect has been unseen past a
//!   grace period, plus per-level pursuit strength.
//! - `perimeter`: search-ring allocation around the last known
//!   position; the ring radius grows with elapsed time and suspect
//!   top speed, units spread evenly (two rings when there are
//!   enough of them).
//! - `hpa`: HPA*-style abstract graph — the walkable grid is
//!   divided into clusters, each cluster becomes a node, adjacent
//!   clusters link when their shared border has a walkable
//!   crossing, and path cost between far cells is a Dijkstra query
//!   over the abstract graph.
//!
//! Honest status: decision-layer math only — no perception
//! raycasts, no unit steering, no dispatch simulation. Visibility
//! and walkability are inputs. See README.

pub mod hpa;
pub mod perimeter;
pub mod wanted;
pub mod witness;

pub use hpa::{build_cluster_graph, AbstractGraph, ClusterGraph};
pub use perimeter::{plan_perimeter, PerimeterPlan};
pub use wanted::WantedState;
pub use witness::{Description, ScheduledReport, VehicleDesc, Witness, WitnessMemory};
