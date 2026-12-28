//! tork_simd — optional SIMD batch math for TorkEngine games.
//!
//! Why a separate module instead of inside tork_ecs: the ECS core
//! is generic storage/scheduling with no math types; forcing glam
//! into every ECS user would bloat the core (Capability without
//! Mandatory Complexity). Games that batch-integrate thousands of
//! agents opt into this module and feed it SoA columns.
//!
//! Dependencies: `wide` (Zlib OR Apache-2.0 OR MIT) for f32x8
//! kernels — AVX2 when the build enables it, SSE2 pairs on baseline
//! x86_64, NEON on aarch64 — and `glam` (MIT OR Apache-2.0) for
//! Vec3A/Mat4 interop. Measured numbers live in the README; run
//! `cargo run --release --example bench` to reproduce.

pub mod batch;
pub mod soa;

pub use batch::{
    distance2_batch, distance2_scalar, integrate, integrate_scalar, transform_points,
};
pub use soa::Soa3;

/// Re-exported so games pin one glam version through this module.
pub use glam;
