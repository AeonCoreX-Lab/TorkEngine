//! tork_scalability — quality scalability for TorkEngine (own
//! Rust implementation, zero dependencies).
//!
//! Three layers, in the order a session uses them:
//!
//! - [`HardwareProbe`]: what the machine reports (VRAM, RAM, CPU
//!   cores/threads, GPU class) reduced to a documented tier score.
//!   The probe is data filled in by the platform layer; this crate
//!   opens no device and queries no OS.
//! - [`select_tier`] / [`TierSelector`]: initial quality tier
//!   (Low / Medium / High / Ultra) from the probe, with VRAM gates
//!   and hysteresis so borderline hardware does not flip tiers
//!   between launches.
//! - [`settings_for`]: the per-tier settings matrix — shadow
//!   resolution, LOD bias, FSR mode, texture budget and friends —
//!   monotone by construction and by test.
//! - [`TierController`]: runtime FPS-driven adjustment. Sustained
//!   frame-time overruns step the tier down; sustained headroom
//!   steps it back up, slower than it went down, with a cooldown
//!   after every change so quality never oscillates.
//!
//! Everything is deterministic and clock-free: frame times are fed
//! in by the caller.
//!
//! ```rust
//! use tork_scalability::{select_tier, settings_for, GpuClass, HardwareProbe, QualityTier};
//!
//! let probe = HardwareProbe {
//!     vram_mb: 8192,
//!     ram_mb: 16384,
//!     cpu_cores: 8,
//!     cpu_threads: 16,
//!     gpu_class: GpuClass::High,
//! };
//! let tier = select_tier(&probe);
//! assert!(tier >= QualityTier::High);
//! assert!(settings_for(tier).shadow_resolution >= 2048);
//! ```

#![forbid(unsafe_code)]

pub mod controller;
pub mod probe;
pub mod settings;
pub mod tier;

pub use controller::{ControllerConfig, TierChange, TierController};
pub use probe::{GpuClass, HardwareProbe};
pub use settings::{settings_for, FsrMode, TierSettings};
pub use tier::{select_tier, QualityTier, TierSelector};
