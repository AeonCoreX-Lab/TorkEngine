//! tork_ecology — living-world simulation for TorkEngine (own Rust
//! implementation, zero dependencies).
//!
//! The RDR2-flavoured half of the engine's world layer: a world that
//! keeps living whether or not the player is watching, and a character
//! who visibly carries the journey on their body.
//!
//! - [`foodchain`]: predator/prey populations with logistic growth
//!   toward a carrying capacity, Holling type-II predation, harvesting
//!   pressure and overhunting depletion (Allee effect + extinction).
//! - [`migration`]: seasonal herd migration between per-season
//!   waypoints, with per-herd departure delays.
//! - [`timeline`]: world evolution over game time — a settlement
//!   grows camp -> hamlet -> village -> town when population,
//!   buildings and food surplus are sustained, and can regress if it
//!   collapses.
//! - [`deform`]: muscle/tendon deformation parameters: dual-quaternion
//!   skinning (DLB) CPU reference, muscle-activation weight
//!   redistribution and bulge, tendon tension, wrinkle factor.
//! - [`weathering`]: character weathering — dirt/blood/sweat
//!   accumulation and washing, hair/beard growth over game days, and
//!   cloth wetness mapped to an XPBD weight / inverse-mass factor.
//!
//! Everything is deterministic: same inputs, same outputs. There is
//! no RNG in this crate; stochastic flavour (weather, hunting luck)
//! is the caller's to inject as input rates.
//!
//! ```rust
//! use tork_ecology::foodchain::{Ecosystem, PredationLink, Species};
//!
//! let mut eco = Ecosystem::new();
//! eco.add_species(Species::prey(1, "deer", 400.0, 0.02, 200.0));
//! eco.add_species(Species::predator(2, "wolf", 60.0, 0.0, 20.0, 0.01));
//! eco.add_link(PredationLink::new(2, 1, 0.001, 0.05, 0.25));
//! let report = eco.step(30.0); // one game month
//! assert!(eco.population(1) > 0.0);
//! assert!(report.predation_deaths > 0.0);
//! ```

#![forbid(unsafe_code)]

pub mod deform;
pub mod foodchain;
pub mod migration;
pub mod timeline;
pub mod weathering;

pub use deform::{
    skin_vertex_dlb, tendon_tension, wrinkle_factor, DualQuat, Muscle, Quat, SkinInfluence,
};
pub use foodchain::{Ecosystem, PopulationStatus, PredationLink, Species, StepReport};
pub use migration::{Herd, MigrationSystem, Season};
pub use timeline::{SettlementStage, SettlementTimeline, TimelineInputs};
pub use weathering::{CharacterWeathering, ClothState, WeatheringEnvironment};

/// Clamp a finite f64 into `[lo, hi]`; NaN becomes `lo`.
pub(crate) fn clamp_f64(v: f64, lo: f64, hi: f64) -> f64 {
    if v.is_nan() {
        lo
    } else if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

/// Clamp a finite f32 into `[lo, hi]`; NaN becomes `lo`.
pub(crate) fn clamp_f32(v: f32, lo: f32, hi: f32) -> f32 {
    if v.is_nan() {
        lo
    } else if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}
