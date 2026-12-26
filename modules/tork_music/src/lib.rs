//! tork_music — interactive music engine for TorkEngine.
//!
//! Layered stems mixed by a smoothed intensity value, beat/bar
//! quantised state transitions and stingers with stem ducking, and
//! a DSP graph model (gain, RBJ biquad EQ, feed-forward compressor)
//! with CPU reference sample processing.
//!
//! Honest limits: this is the control/DSP model layer — no audio
//! device output, no sample decoding or streaming, stems are gain
//! values the audio backend applies to its own voices. The DSP
//! graph is a linear chain (branching/sends queued) and reference
//! processing is per-sample scalar, not SIMD real-time.

pub mod dsp;
pub mod engine;
pub mod stems;
pub mod stinger;
pub mod transport;

pub use dsp::{db_to_gain, gain_to_db, rms, Biquad, BiquadKind, Compressor, DspChain, DspNode};
pub use engine::{EngineEvents, MusicEngine, MusicState};
pub use stems::{Stem, StemMixer};
pub use stinger::{ScheduledStinger, Stinger, StingerQueue};
pub use transport::{Quantize, Transport};
