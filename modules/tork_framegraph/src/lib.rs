//! tork_framegraph — data-driven render frame graph for TorkEngine.
//!
//! Passes declare the resources they read and write; the graph derives
//! execution order, dead-pass culling, synchronisation barriers and
//! transient-memory aliasing. Own modular Rust implementation; design
//! ideas studied from O3DE's Atom pass system and Dagor's
//! daFrameGraph (see `docs/o3de-dagor-study.md`), no code copied.

pub mod alias;
pub mod graph;
pub mod pass;
pub mod resource;

pub use alias::{AliasPlan, Allocation, LiveInterval};
pub use graph::{Barrier, CompiledGraph, FrameGraph, GraphError};
pub use pass::{PassDesc, PassKind};
pub use resource::{Access, Lifetime, ResourceDesc, ResourceKind};
