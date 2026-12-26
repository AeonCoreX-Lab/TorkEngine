//! tork_base — creature base automation for TorkEngine (own Rust
//! implementation, zero dependencies).
//!
//! The Palworld-flavoured half of the engine's world layer: captured
//! creatures run a base while the player is away, and the state that
//! produces replicates cheaply to other players.
//!
//! - [`jobboard`]: work-suitability assignment (best creature for the
//!   job, by priority), haulage logistics (loads split by carry
//!   capacity, trip/ETA planning) and a need solver that pulls hungry
//!   or exhausted creatures off work to eat/sleep within the base's
//!   food and bed limits.
//! - [`capture`]: capture probability from health, status effect,
//!   device tier and awareness, with seeded shake checks.
//! - [`breeding`]: deterministic seeded trait/stat inheritance with
//!   mutation, so a breeding result is reproducible from its seed.
//! - [`offscreen`]: abstract production simulation for unloaded
//!   bases — facilities consume/produce against inventory with
//!   power and worker-upkeep limits, capped offline duration.
//! - [`replication`]: dirty-flag delta replication: only changed
//!   entries/fields are encoded into a compact binary delta that a
//!   replica applies; unchanged state costs zero bytes.
//!
//! All randomness is seeded and deterministic (splitmix64); there is
//! no entropy source and no external dependency.

#![forbid(unsafe_code)]

pub mod breeding;
pub mod capture;
pub mod jobboard;
pub mod offscreen;
pub mod replication;

pub use breeding::{breed, BreedingConfig, Offspring, Parent, Trait};
pub use capture::{attempt_capture, capture_probability, CaptureOutcome, CaptureParams, StatusEffect};
pub use jobboard::{
    Creature, HaulPlan, HaulTask, Job, JobBoard, NeedAction, WorkKind,
};
pub use offscreen::{simulate_offline, Facility, OfflineReport};
pub use replication::{DeltaOp, ReplicationState, Value};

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

/// splitmix64: tiny deterministic RNG shared by capture/breeding.
#[derive(Debug, Clone)]
pub(crate) struct Rng(pub u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed ^ 0x9E37_79B9_7F4A_7C15)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in [0, 1).
    pub fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Uniform in [0, n); n must be > 0.
    pub fn below(&mut self, n: u64) -> u64 {
        if n == 0 {
            0
        } else {
            self.next_u64() % n
        }
    }

    pub fn chance(&mut self, p: f64) -> bool {
        self.next_f64() < clamp_f64(p, 0.0, 1.0)
    }
}
