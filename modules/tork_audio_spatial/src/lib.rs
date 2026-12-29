//! tork_audio_spatial — spatial audio for TorkEngine.
//!
//! Two backends, one batched API shape (one call per block for
//! all sources, never per-entity):
//!
//! - **Pure-Rust reference model** (always available, default):
//!   distance attenuation, equal-power azimuth panning with head
//!   shadow and rear/elevation shaping, occlusion gain+muffling,
//!   3-band air absorption, ITD delay and doppler resampling.
//!   [`Mixer::mix`] renders interleaved stereo; [`spatialize_batch`]
//!   exposes the raw per-source gains for meters/culling/EQ.
//! - **Steam Audio** (feature `steam-audio`, opt-in, never
//!   default): FFI to the pinned v4.8.1 C API — context, default
//!   HRTF, direct + binaural effects — linked from a library the
//!   developer builds from source with IPP off. See README for
//!   the pin, licence and build instructions.
//!
//! - **Lock-free snapshot** ([`snapshot`]): the game thread
//!   publishes an immutable listener+emitter snapshot through a
//!   triple buffer; the audio thread pins and reads it without
//!   locks, blocking, or torn state.
//!
//! Honest status: the Rust model is HRTF-*ish* (no measured HRTF
//! convolution, pinna cues, reverb or geometry simulation;
//! occlusion is an input). The Steam Audio wrapper binds only
//! direct+binaural effects, not scene/simulator/reflections, and
//! was type-checked here but not run against a built `libphonon`
//! (see README).

pub mod batch;
pub mod math;
pub mod model;
pub mod snapshot;

#[cfg(feature = "steam-audio")]
pub mod ffi;

pub use batch::{spatialize_batch, Mixer, SourceInput};
pub use math::Vec3;
pub use model::{spatialize, Listener, Source, SpatialGain};
pub use snapshot::{spatialize_snapshot, AudioSnapshot, SnapshotChannel, SnapshotGuard};

/// Which backend a build contains (for registry/diagnostics).
pub const BACKEND: &str = if cfg!(feature = "steam-audio") {
    "steam-audio (opt-in) + rust-reference"
} else {
    "rust-reference"
};
