//! tork_postfx — post-processing for TorkEngine (own Rust
//! implementation, zero dependencies).
//!
//! TorkEngine has exactly one renderer: Godot's RenderingDevice
//! (Vulkan). This crate is the CPU reference and planning layer for
//! three compositor effects; GPU shader wiring lives in `gpu/`
//! and its proof level is stated in `docs/gpu-wiring.md`, not
//! claimed here:
//!
//! - [`contact_shadow`]: screen-space contact shadows. A ray march
//!   from each shaded pixel toward the light over the depth buffer,
//!   catching the small-scale occlusion shadow maps miss (feet on
//!   ground, objects on tables). Parameters, validation, and a CPU
//!   reference implementation over a linear-depth buffer.
//! - [`cas`]: Contrast Adaptive Sharpening — AMD FidelityFX CAS
//!   algorithm (published, MIT) reimplemented in own Rust as a CPU
//!   reference over an RGB float image. Per-pixel adaptive weight
//!   from the 3x3 neighbourhood; sharpens edges without ringing
//!   flat areas.
//! - [`ssgi`]: screen-space global illumination parameters,
//!   validation, and the dispatch descriptor (push constants +
//!   workgroup counts) the GPU pass consumes.
//! - [`ssgi_solver`]: the real SSGI gather on CPU — hemisphere
//!   rays, screen-space depth marching with thickness window,
//!   temporal accumulation, bilateral denoise — the ground truth
//!   the GPU ray-march port diffs against.
//! - [`ssgi_gpu`]: dispatch plan + push-constant layout for the
//!   SSGI ray-march/denoise compute shaders.
//! - [`mlab`]: moment-based order-independent transparency
//!   (MLAB-style, optional tier, off by default) — absorbance
//!   power moments + quadrature reconstruction, exact up to
//!   three distinct depths, CPU reference for the GPU tier.
//! - [`mlab_gpu`]: dispatch contract (modes, fragment record
//!   packing, push constants, tier caps, buffer plan) for
//!   `gpu/shaders/mlab_oit.glsl`, lavapipe parity-asserted
//!   against the CPU reference and sorted-alpha A/B.
//! - [`atmosphere`]: Hillaire 2020 atmosphere LUTs (transmittance,
//!   multiple scattering, sky-view, aerial perspective) as a CPU
//!   reference for `gpu/shaders/atmosphere_sky.glsl`; day-night
//!   sky, sun disc composited separately, budget/full tiers.
//! - [`atmosphere_gpu`]: dispatch contract (modes, bindings,
//!   push constants, step counts) for the harness-dispatched
//!   LUT builds + frame composite (reverse-Z linear-depth
//!   conversion, aerial apply, blit back), lavapipe
//!   readback-asserted.
//!
//! ```rust
//! use tork_postfx::cas::{sharpen, CasParams};
//!
//! // A flat image is unchanged by CAS at any sharpness (to float
//! // precision).
//! let img = vec![[0.5f32, 0.25, 0.75]; 16];
//! let out = sharpen(&img, 4, 4, &CasParams::new(0.8).unwrap()).unwrap();
//! assert!(out.iter().zip(&img).all(|(o, i)|
//!     (0..3).all(|ch| (o[ch] - i[ch]).abs() < 1e-5)));
//! ```

#![forbid(unsafe_code)]

pub mod atmosphere;
pub mod atmosphere_gpu;
pub mod cas;
pub mod contact_shadow;
pub mod mlab;
pub mod mlab_gpu;
pub mod ssgi;
pub mod ssgi_gpu;
pub mod ssgi_solver;

pub use cas::{CasError, CasParams};
pub use contact_shadow::{
    compute_occlusion, trace_pixel, CameraParams, ContactShadowError, ContactShadowParams,
    DepthBuffer,
};
pub use mlab::{
    descriptor as mlab_descriptor, resolve_pixel as mlab_resolve_pixel, Fragment as MlabFragment,
    MlabDescriptor, MlabError, MlabParams, MomentBuffer, MomentPixel,
};
pub use mlab_gpu::{MlabGpuPlan, MlabMode, MlabPush, MlabTier};
pub use ssgi::{SsgiDescriptor, SsgiError, SsgiParams};
pub use ssgi_gpu::{SsgiDenoisePushConstants, SsgiGpuPlan, SsgiGpuPushConstants};
pub use ssgi_solver::{
    bilateral_denoise, solve as ssgi_solve, GBuffer, SolverConfig, TemporalAccumulator,
};
