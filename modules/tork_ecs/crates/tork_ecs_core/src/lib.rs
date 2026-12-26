//! tork_ecs_core — TorkEngine's ECS core in Rust.
//!
//! Bevy-inspired design, own implementation: archetype/chunk storage,
//! typed queries with parallel iteration, system schedule with stages
//! and priority, resources, double-buffered events, change detection,
//! deferred commands, plugins. No engine dependency; the Godot binding
//! lives in `tork_ecs_godot`.
//!
//! Rules: modular (one concern per file), real implementation only —
//! no stubs. Licence: MIT (see docs/licence-audit.md; no Bevy code
//! copied, design ideas only).

mod hierarchy;
mod query;
mod schedule;
mod snapshot;
mod storage;
mod world;

pub use hierarchy::Hierarchy;
pub use schedule::{Access, RunCondition, Schedule};
pub use storage::{Archetype, Chunk, Column, ComponentId, Entity, TypedColumn, CHUNK_CAPACITY};
pub use world::{Component, Plugin, World};
