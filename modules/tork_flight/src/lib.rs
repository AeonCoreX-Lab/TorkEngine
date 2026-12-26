//! tork_flight — flight-simulation profile for TorkEngine.
//!
//! Own Rust implementation, zero external dependencies:
//! - `aero`: blade-element aerodynamics. Each lifting surface gets
//!   its own angle of attack from the local airflow, a lift/drag
//!   coefficient curve with stall, and a force + torque about the
//!   body origin. Summing surfaces (wings, tail, control surfaces
//!   with deflected chord/normal axes) gives the total aero load.
//! - `origin`: floating origin. World positions stay in f64; the
//!   render/physics-local frame is f32 relative to a snapped origin
//!   that rebases when the focus travels too far, so precision near
//!   the camera does not degrade at planetary distances.
//! - `atmosphere`: Rayleigh/Mie scattering coefficients, scale
//!   heights, phase functions, and horizon geometry (distance, dip,
//!   curvature drop) for a spherical planet.
//! - `profile`: build-profile descriptor. JSBSim (LGPL) and Cesium
//!   Native (Apache-2.0 expected) are recorded as optional,
//!   verify-before-link, and never default-enabled. Default physics
//!   stays Jolt; there is exactly one renderer.
//!
//! Honest status: the aero model is a coefficient-curve blade
//! element, not CFD and not a certified flight model — no
//! compressibility, no ground effect, no propwash, no unsteady
//! effects. Atmosphere values are Earth-like presets for rendering,
//! not a weather model. See README.

pub mod aero;
pub mod atmosphere;
pub mod origin;
pub mod profile;

pub use aero::{AeroResult, AeroSurface, Vec3};
pub use atmosphere::AtmosphereParams;
pub use origin::FloatingOrigin;
pub use profile::{flight_build_profile, ExternalDep, FlightBuildProfile};
