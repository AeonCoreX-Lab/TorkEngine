//! tork_upscale — FSR compositor-pass logic for TorkEngine (own
//! Rust implementation, zero dependencies).
//!
//! TorkEngine has exactly one renderer: Godot's RenderingDevice
//! (Vulkan). This crate is the CPU side of its temporal-upscaling
//! compositor pass — everything that must be decided and validated
//! before a dispatch is recorded:
//!
//! - [`QualityMode`]: FSR Native AA / Quality / Balanced /
//!   Performance / Ultra Performance render scales.
//! - [`DynamicResolution`]: frame-time-budget controller with EMA
//!   smoothing, hysteresis, bounded steps and cooldown.
//! - [`JitterSequence`]: Halton(2, 3) sub-pixel jitter with AMD's
//!   `8 * ratio^2` phase-count guidance.
//! - [`UpscaleParams`]: sharpness, reactive/transparency mask
//!   scales, exposure, motion-vector scale, depth conventions —
//!   validated totally, on the CPU.
//! - [`CompositorPassDescriptor`]: one frame's pass, mapped onto
//!   Godot's `CompositorEffect` (callback stage, motion vectors,
//!   resolved colour/depth, `scaling_3d_scale`, `fsr_sharpness`)
//!   and onto the push-constant block the compute shader reads.
//!
//! Backend rule, enforced in code: FSR 3.1 (MIT, verified in
//! `docs/licence-audit.md`) is the default; Intel XeSS (binary-only,
//! Intel Simplified Software License) is never a default and a
//! descriptor selecting it without an explicit opt-in
//! acknowledgement fails validation.
//!
//! - [`fsr_sdk`]: AMD FidelityFX SDK v1.1.4 (FSR 3.1.4, MIT)
//!   dispatch — `repr(C)` mirrors of the pinned SDK structs
//!   (layout-verified against the upstream headers), context and
//!   dispatch builders from a validated descriptor, FFI
//!   declarations behind the off-by-default `fsr-sdk` feature.
//! - [`xess`]: Intel XeSS opt-in-only descriptor and dynamic-load
//!   symbol boundary. Binary-only under the Intel Simplified
//!   Software License; never a default, never required, no Intel
//!   struct layouts re-declared.
//!
//! Honest status: this crate does not contain AMD's FSR 3.1 shader
//! code and does not dispatch anything on a GPU. The remaining
//! step is native-handle extraction from Godot's RenderingDevice
//! (GDExtension or upstream patch) plus linking the SDK build;
//! `examples/fsr_compositor/` wires the real Godot pass around an
//! own RCAS-style sharpening + reactive-mask compute shader in the
//! meantime. See the crate README for the full limit list.
//!
//! ```rust
//! use tork_upscale::{CompositorPassDescriptor, JitterSequence, QualityMode};
//!
//! let mut pass = CompositorPassDescriptor::for_quality(QualityMode::Quality, (1920, 1080));
//! assert_eq!(pass.input_size, (1280, 720));
//! let mut jitter = JitterSequence::new(QualityMode::Quality.upscale_factor());
//! pass.jitter_offset = jitter.next_offset();
//! pass.validate().unwrap();
//! assert_eq!(pass.stage.godot_value(), 4); // EFFECT_CALLBACK_TYPE_POST_TRANSPARENT
//! ```

pub mod descriptor;
pub mod drs;
pub mod fsr_sdk;
pub mod jitter;
pub mod params;
pub mod quality;
pub mod xess;

pub use descriptor::{Backend, CallbackStage, CompositorPassDescriptor, DescriptorError};
pub use drs::{DrsConfig, DrsConfigError, DrsDecision, DynamicResolution};
pub use jitter::{phase_count, radical_inverse, JitterSequence};
pub use params::{DepthConfig, Exposure, ParamError, UpscaleParams};
pub use quality::QualityMode;
