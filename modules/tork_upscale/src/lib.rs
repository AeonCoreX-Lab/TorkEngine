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
//! - [`dispatch_gate`]: real-device gate for the SDK dispatch —
//!   device facts (Vulkan version, subgroup, float16, texture
//!   cap) + mobile opt-in in, path + refusal/warning reasons out;
//!   fails toward the phone-verified shader pass, never silently.
//! - [`policy`]: platform policy — desktop/console prefer the
//!   FSR 3.1 SDK temporal dispatch; Android/other mobile default
//!   to the phone-verified shader upscale pass, with the SDK path
//!   there explicit opt-in only (rejected without the
//!   acknowledgement, never silently downgraded).
//! - [`xess`]: Intel XeSS opt-in-only descriptor and dynamic-load
//!   symbol boundary. Binary-only under the Intel Simplified
//!   Software License; never a default, never required, no Intel
//!   struct layouts re-declared.
//! - [`temporal`]: own temporal accumulation / reprojection core
//!   (motion-vector reprojection, nearest-depth dilation,
//!   depth-ratio disocclusion rejection, reactive/transparency
//!   masks, YCoCg variance-clipped history, Lanczos-2 upsample,
//!   jitter and exposure handling) as a CPU reference, plus
//!   `shaders/temporal_upscale.glsl`, the compute shader
//!   implementing the same math contract for Godot's
//!   RenderingDevice. Informed by AMD's published FSR technique
//!   descriptions and the temporal-supersampling literature; no
//!   AMD code copied, and not a claim of FSR 3.1 quality (no
//!   pixel locks, luminance pyramid or shading-change logic).
//!
//! - [`ncnn_offline`]: offline (cook-time, never runtime)
//!   texture upscale pipeline targeting Tencent NCNN
//!   (BSD-3-Clause) for ESRGAN-class weights: tiling with
//!   feathered stitching, premultiplied alpha, linear-light
//!   filtering, a training-free edge-directed backend, an
//!   own small SRCNN-style model with NCNN `.param`/`.bin`
//!   export, and an external NCNN-tool backend that refuses
//!   unclear-licence weights.
//!
//! Honest status: this crate does not contain AMD's FSR 3.1 shader
//! code. The AMD SDK dispatch (component + Vulkan backend built
//! from the pinned source, shader blobs from TorkEngine's own
//! glslang/SPIR-V-reflection generator) is proven end to end on
//! Mesa lavapipe — CPU Vulkan, not a real-GPU visual or
//! performance proof — including in-engine, through the
//! patch-layer driver callback (`patches/0002`) and the
//! `TorkFsrUpscaler` GDExtension. Still queued: a real-GPU run
//! (desktop first, then Android hardware) against the checklist
//! in `docs/fsr-verification.md`; until then Android defaults to
//! the phone-verified shader pass and the SDK path there is
//! explicit opt-in only. See the crate README for the full
//! limit list.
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
pub mod dispatch_gate;
pub mod drs;
pub mod fsr_sdk;
pub mod jitter;
pub mod ncnn_offline;
pub mod params;
pub mod policy;
pub mod quality;
pub mod temporal;
pub mod xess;

pub use descriptor::{Backend, CallbackStage, CompositorPassDescriptor, DescriptorError};
pub use drs::{DrsConfig, DrsConfigError, DrsDecision, DynamicResolution};
pub use jitter::{phase_count, radical_inverse, JitterSequence};
pub use params::{DepthConfig, Exposure, ParamError, UpscaleParams};
pub use policy::{
    check_selection, current_platform, decide, preferred_path, PlatformClass, PolicyError,
    UpscaleDecision, UpscalePath,
};
pub use quality::QualityMode;
