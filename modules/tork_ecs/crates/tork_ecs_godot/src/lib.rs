//! TorkEngine ECS Godot binding: exposes tork_ecs_core (archetype/chunk
//! storage) to GDScript as TorkWorld/TorkEcsNode with dynamic Variant
//! components. Engine code is Rust; GDScript only calls this API.

mod node;
mod world;

use godot::prelude::*;

struct TorkEcsExtension;

#[gdextension]
unsafe impl ExtensionLibrary for TorkEcsExtension {}
