//! tork_city — procedural city & traffic for TorkEngine
//! (own Rust implementation, zero dependencies).
//!
//! - [`grid`]: deterministic seeded block generation with land
//!   use and building footprints/heights (centre-tall skyline).
//! - [`lane`]: directed lane graph over intersections, right-hand
//!   lane offsets, Dijkstra routing to agent waypoints.
//! - [`signal`]: two-axis signal phase cycle as a pure function
//!   of time, with per-intersection offsets.
//! - [`traffic`]: lane-following agents with desired speed,
//!   leader-gap and red-light braking.
//! - [`pedestrian`]: waypoint walking, density-dependent speed,
//!   signal-gated crossings.
//! - [`streaming`]: vertical (Y-layer) streaming cell selection
//!   and load/unload diffing.
//!
//! ```rust
//! use tork_city::{generate_city, CityConfig, LaneGraph};
//! let cfg = CityConfig { seed: 7, ..Default::default() };
//! let city = generate_city(cfg);
//! assert_eq!(city.blocks.len(), 64);
//! assert!(city.building_count() > 0);
//! let graph = LaneGraph::from_city(&cfg, 3.5, 13.9);
//! let route = graph.route(graph.node_id(0, 0), graph.node_id(8, 8)).unwrap();
//! assert_eq!(route.len(), 16); // Manhattan path across the grid
//! ```

#![forbid(unsafe_code)]

pub mod geom;
pub mod grid;
pub mod lane;
pub mod pedestrian;
pub mod signal;
pub mod streaming;
pub mod traffic;

pub use geom::{Rng, Vec2};
pub use grid::{generate_city, Block, Building, City, CityConfig, LandUse};
pub use lane::{Axis, LaneEdge, LaneGraph};
pub use pedestrian::{
    density_in_area, density_speed_factor, PedWaypoint, Pedestrian, FREE_FLOW_DENSITY, JAM_DENSITY,
};
pub use signal::{SignalPhase, SignalTiming};
pub use streaming::{streaming_diff, CellCoord, StreamingConfig};
pub use traffic::{leader_gap, TrafficAgent};
