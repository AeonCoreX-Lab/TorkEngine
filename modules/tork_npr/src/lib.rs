//! tork_npr — anime / NPR shading CPU reference for TorkEngine
//! (own Rust implementation, zero dependencies).
//!
//! - [`toon`]: two- and three-tone ramps over a half-Lambert term.
//! - [`face_shadow`]: SDF face-shadow thresholding with mirrored
//!   sampling and a near-vertical-light fade.
//! - [`rim`]: fresnel rim light with a crisp cut and light gating.
//! - [`outline`]: inverse-hull outline extrusion, including
//!   constant-screen-width scaling.
//! - [`hair`]: quantised anisotropic hair highlight band.
//! - [`interior`]: interior-mapping room ray/box selection with
//!   deterministic per-window room choice and atlas UV mapping.
//!
//! This is a CPU reference: the same algebra the GPU shaders will
//! run, kept testable on the CPU. No renderer wiring lives here.
//!
//! ```rust
//! use tork_npr::{half_lambert, ThreeTone, Vec3};
//! let ramp = ThreeTone::default();
//! let h = half_lambert(Vec3::new(0.0, 0.0, 1.0), Vec3::new(0.0, 0.0, 1.0));
//! assert_eq!(ramp.tone_index(h), 2); // facing the light: lit tone
//! assert!(ramp.shade(0.0) < ramp.shade(0.5));
//! assert!(ramp.shade(0.5) < ramp.shade(1.0));
//! ```

#![forbid(unsafe_code)]

pub mod face_shadow;
pub mod hair;
pub mod interior;
pub mod outline;
pub mod rim;
pub mod toon;
pub mod vec3;

pub use face_shadow::{FaceSide, SdfFaceShadow};
pub use hair::HairHighlight;
pub use interior::{atlas_uv, room_for_window, sample_room, trace_room, InteriorHit, RoomFace};
pub use outline::Outline;
pub use rim::RimLight;
pub use toon::{half_lambert, ThreeTone, TwoTone};
pub use vec3::{Rgb, Vec3};
