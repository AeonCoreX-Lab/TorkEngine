//! tork_crash — vehicle crash deformation.
//!
//! Own Rust implementation, zero external dependencies:
//! - `deform`: vertex impact deformation. An impact pushes vertices
//!   near the contact point along the impact direction with a
//!   smooth falloff; dents accumulate permanently across impacts
//!   and are clamped to a maximum depth. `repair` lerps damage
//!   back out.
//! - `joint`: breakable joints (doors, bumpers, wheels...) that
//!   fail instantly past their force/torque limits or gradually
//!   through fatigue damage under sustained near-limit load.
//! - `zones`: named damage zones (engine, fuel tank, cabin...) with
//!   health, falloff damage from impact points, state thresholds,
//!   and an overall integrity figure.
//!
//! Honest status: cosmetic/gameplay deformation, not crash
//! physics — no material model, no self-collision, no structural
//! simulation. The caller supplies impact point/direction/depth
//! from its physics step (default physics stays Jolt). See README.
//!
//! - `report`: crash *reporting* (separate concern, same crate
//!   name): structured JSON crash reports with breadcrumbs, an
//!   opt-in panic hook, an atomic on-disk queue, privacy
//!   redaction, and a consent-gated upload payload builder with
//!   retry policy. Rust panics only — plus an own Tork minidump
//!   container (`TORKDMP1`, not Microsoft MDMP, panic-only, no
//!   registers/memory/native unwinding) beside the JSON report.
//!   No native minidump capture, no symbolication, no HTTP
//!   sending. See README.

pub mod deform;
pub mod joint;
pub mod report;
pub mod zones;

pub use deform::{DeformableBody, ImpactReport, Vec3};
pub use joint::{BreakableJoint, JointState};
pub use zones::{DamageZone, DamageZones, ZoneState};
