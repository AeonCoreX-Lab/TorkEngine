//! TorkEngine ECS simulation core — Rust GDExtension (godot-rust).
//! Bevy-inspired design (ECS, data-oriented columns, systems, plugins
//! as modular registration), implemented in Rust for TorkEngine.
//! Renderer/editor remain Godot's; this module is simulation only.

mod node;
mod world;

use godot::prelude::*;

struct TorkEcsExtension;

#[gdextension]
unsafe impl ExtensionLibrary for TorkEcsExtension {}
