//! tork_vehicle — simcade vehicle dynamics for TorkEngine.
//!
//! Own Rust implementation from published methods: the Pacejka
//! "magic formula" tire curve family (Pacejka, *Tire and Vehicle
//! Dynamics*) and brush-model combined-slip weighting, as concepts.
//! No code was copied from Open-Car-Dynamics, Chrono, KinetiForge or
//! any other vehicle library.
//!
//! This module sits **above/alongside** TorkEngine's default physics
//! (Jolt): it computes tire/suspension/drivetrain forces for one
//! vehicle body and integrates that body's planar motion itself, or
//! the caller can read the per-wheel forces and apply them through
//! Jolt. It never replaces the default physics backend.
//!
//! Model summary: planar (top-down) body with yaw, four wheels with
//! spin dynamics, vertical load from static distribution plus
//! longitudinal/lateral transfer (dive/squat, anti-roll split),
//! multi-sample contact-patch averaging, surface grip table, tire
//! temperature/wear, torque-curve engine with gears/clutch/diff
//! (open/LSD, FWD/RWD/AWD) and turbo boost, and toggleable simcade
//! assists (ABS, TCS, stability, auto-countersteer). Integration is
//! fixed-substep (default 120 Hz) and deterministic: no randomness,
//! no hash-map iteration, same inputs give bit-identical outputs.
//!
//! Honest limits: no camber/toe geometry, no pneumatic trail
//! (tire relaxation lag is modelled), no aero lift/downforce curves (simple drag),
//! no terrain height or jumps (flat ground per wheel surface), load
//! transfer uses the previous substep's acceleration. It is a
//! Forza-style simcade model, not a motorsport simulator.

pub mod assists;
pub mod drivetrain;
pub mod math;
pub mod surface;
pub mod suspension;
pub mod tire;
pub mod vehicle;

pub use assists::Assists;
pub use drivetrain::{DiffKind, DriveLayout, Drivetrain, DrivetrainConfig};
pub use math::Vec2;
pub use surface::{Surface, SurfaceProps};
pub use suspension::{Suspension, SuspensionConfig};
pub use tire::{combined_slip_force, pacejka, TireConfig};
pub use vehicle::{DriverInput, Vehicle, VehicleConfig, WheelState, FL, FR, RL, RR};
