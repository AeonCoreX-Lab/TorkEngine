//! tork_combat — martial combat timing layer.
//!
//! The feel-and-timing pieces of wuxia combat as pure logic:
//! hit-stop freeze and micro time-dilation (near-miss slow-mo)
//! on one eased time scale; parry/deflect windows with perfect/
//! normal/early/late judgement and reflected deflect velocity;
//! a chi telekinesis constraint (grab, PD-spring hold with
//! gravity compensation, force/distance break, mass-scaled
//! throw); and acupressure point status effects (leg meridian,
//! qi gate, arm meridian, temple, breath) combining into
//! gameplay multipliers.
//!
//! Forces and velocities computed here are applied by the caller
//! to bodies on TorkEngine's default Jolt physics; this layer
//! never replaces the physics backend and owns no clock — real
//! dt is fed in. CPU reference logic only; editor/GDExtension
//! wiring is queued, not present.

pub mod acupressure;
pub mod chi;
pub mod parry;
pub mod timing;
pub mod vec3;

pub use acupressure::{Acupoint, AcupressureState, Modifiers, StatusEffect};
pub use chi::{ChiConfig, ChiConstraint, ChiEvent, ChiState};
pub use parry::{deflect_velocity, ParryOutcome, ParryWindow};
pub use timing::TimeControl;
pub use vec3::Vec3;
