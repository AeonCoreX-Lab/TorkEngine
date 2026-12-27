//! tork_postfx — post-processing for TorkEngine (own Rust
//! implementation, zero dependencies).
//!
//! TorkEngine has exactly one renderer: Godot's RenderingDevice
//! (Vulkan). This crate is the CPU reference and planning layer for
//! three compositor effects; the GPU passes are queued, and nothing
//! here claims a GPU run:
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

pub mod cas;
pub mod contact_shadow;
pub mod ssgi;
pub mod ssgi_solver;

pub use cas::{CasError, CasParams};
pub use contact_shadow::{
    compute_occlusion, trace_pixel, CameraParams, ContactShadowError, ContactShadowParams,
    DepthBuffer,
};
pub use ssgi::{SsgiDescriptor, SsgiError, SsgiParams};
pub use ssgi_solver::{bilateral_denoise, solve as ssgi_solve, GBuffer, SolverConfig, TemporalAccumulator};
