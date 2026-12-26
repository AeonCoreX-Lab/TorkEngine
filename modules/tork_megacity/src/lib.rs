//! tork_megacity — large-city streaming / water / replication
//! support.
//!
//! Own Rust implementation, zero external dependencies:
//! - `streaming`: predictive cell streaming. Cells are prioritised
//!   by distance to where the player *will be* (velocity lookahead),
//!   not where they are, with separate load/unload radii so cells
//!   do not thrash at the boundary.
//! - `buoyancy`: a sum-of-sines wave field (height + numeric
//!   normal) and a sample-point buoyancy body producing force and
//!   torque, plus spray events when a point slams into the water
//!   faster than a threshold.
//! - `interest`: interest management for replication — entities
//!   outside the area of interest are filtered out, and the rest
//!   share a bandwidth budget, nearer/more important entities
//!   getting higher update rates first.
//!
//! Honest status: policy/math layer only — no asset loading, no
//! water rendering, no network transport. See README.

pub mod buoyancy;
pub mod interest;
pub mod streaming;

pub use buoyancy::{BuoyancyResult, BuoyantBody, SprayEvent, Vec3, Wave, WaveField};
pub use interest::{Allocation, InterestEntity, InterestManager};
pub use streaming::{CellCoord, StreamingPredictor};
