//! tork_particle — GPU particle + ribbon + 2D skeletal.
//!
//! Deterministic CPU reference particle system (SoA storage,
//! emitter, gravity/drag/wind/curl-noise/attractor forces, lifetime
//! curves), camera-facing ribbon trails from point history, and 2D
//! skeletal mesh deformation (affine bones, weighted linear-blend
//! skinning, grid-mesh triangulation).
//!
//! Honest limits: particles run on CPU here — the compute-shader
//! port is QUEUED; `descriptor` only fixes the buffer/dispatch
//! contract the GPU version must match. Curl flow is a finite-
//! difference approximation, not true curl noise. Ribbons are
//! camera-facing strips (no twist/roll control). 2D skinning is
//! linear-blend (volume loss at sharp bends), parents must precede
//! children in the bone list.

pub mod descriptor;
pub mod noise;
pub mod particle;
pub mod ribbon;
pub mod skeletal2d;

pub use descriptor::{BufferDesc, BufferKind, ComputeDescriptor};
pub use noise::{curl_flow, value_noise};
pub use particle::{Curve, Emitter, Forces, ParticleSystem};
pub use ribbon::{Ribbon, RibbonPoint, RibbonVertex};
pub use skeletal2d::{grid_mesh, Affine2, Bone2d, Skeleton2d, Vertex2d};
