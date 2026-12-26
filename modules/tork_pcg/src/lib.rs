//! tork_pcg — procedural-content-generation graph core for TorkEngine.
//!
//! Own implementation, zero dependencies. A [`Graph`] is a DAG of
//! typed [`NodeKind`]s — noise field, mask threshold, seeded scatter,
//! spline path, slope/height filter, transform jitter, merge —
//! evaluated in topological order with cycle detection. Evaluation is
//! deterministic: same graph + same seeds = same points, every run,
//! on every platform (integer-hash noise/RNG, id-ordered scheduling).
//!
//! Typical chain: NoiseField -> MaskThreshold -> Scatter -> Filter ->
//! Jitter, optionally merged with a SplinePath's points.

pub mod graph;
pub mod nodes;
pub mod noise;
pub mod rng;
pub mod types;

pub use graph::{Graph, NodeId, PcgError};
pub use nodes::NodeKind;
pub use types::{Field, Point, Value};
