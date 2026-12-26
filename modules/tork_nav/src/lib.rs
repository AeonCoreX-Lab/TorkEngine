//! tork_nav — dynamic navmesh for TorkEngine (own Rust
//! implementation of the Detour TileCache idea on a tiled grid).
//!
//! Licence note: Recast/Detour are zlib-licensed (expected; verify
//! from the upstream repository before ever vendoring any of its
//! code). No Recast/Detour code was copied or ported — the tiled
//! rebuild queue, A*, line-of-sight and smoothing here are written
//! from the published concepts.
//!
//! Model: a `width × height` grid of cells grouped into tiles.
//! Static geometry (`set_base_blocked_rect`) and dynamic obstacles
//! (circles/rects) dirty only the tiles they overlap;
//! `update(budget)` rebuilds that many tiles per call, so obstacle
//! changes cost a bounded slice per frame. Queries run A*
//! (8-directional, no corner cutting, area costs, deterministic
//! tie-breaking) over the *built* tiles, with optional partial
//! paths, start/goal snapping and line-of-sight smoothing.
//! `PathFollower` + `CrowdHook` feed waypoints to a crowd/steering
//! system such as tork_crowd, and flag replans when tiles rebuild.
//!
//! Honest status: this is a 2D grid, not a polygon navmesh — no
//! height, no off-mesh links, no exact funnel; smoothing is greedy
//! string pulling over cell centres, and obstacle edges are
//! accurate to half a cell (cell-centre rasterisation). Agents
//! larger than a cell need the level/obstacles inflated by their
//! radius; there is no built-in agent-radius erosion yet.

pub mod astar;
pub mod follower;
pub mod mesh;
pub mod obstacle;
mod tile;
pub mod vec2;

pub use follower::{CrowdHook, PathFollower};
pub use mesh::{NavMesh, Path, PathOptions, PathStatus};
pub use obstacle::{ObstacleId, ObstacleShape};
pub use vec2::Vec2;
