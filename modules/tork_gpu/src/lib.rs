//! tork_gpu — GPU wiring layer for TorkEngine (own Rust
//! implementation, zero dependencies).
//!
//! TorkEngine has exactly one renderer: Godot's RenderingDevice
//! (Vulkan). The engine modules (`tork_hiz`, `tork_postfx`,
//! `tork_upscale`, `tork_ocean`, `tork_particle`, `tork_foliage`,
//! `tork_deform`, `tork_gi`) each define CPU reference logic and a
//! pass contract; this crate is the layer that wires those passes
//! into one frame: it declares the passes and their resource
//! reads/writes, derives dependencies, inserts barriers between
//! dependent dispatches, computes resource lifetimes and transient
//! aliasing, sizes dispatches, and emits the PSO prewarm plan that
//! feeds `tork_pso`.
//!
//! The Godot-side executor is the CompositorEffect harness in
//! `gpu/` at the repository root: it runs a pass list of compute
//! shaders through the RenderingDevice, placing
//! `compute_list_add_barrier` exactly where this graph's compiled
//! schedule puts barrier steps.
//!
//! Honest status: the graph logic is CPU-verified by this crate's
//! tests; harness shaders compile to SPIR-V and dispatch on Mesa
//! lavapipe in CI (CPU Vulkan), which is not a real-GPU visual or
//! performance proof. Device proof levels are stated in
//! `docs/gpu-wiring.md`.
//!
//! ```rust
//! use tork_gpu::{standard_frame, CompileOptions, FrameConfig};
//!
//! let graph = standard_frame(&FrameConfig::default()).unwrap();
//! let compiled = graph.compile(CompileOptions::default()).unwrap();
//! // FSR is the default upscale backend; XeSS never appears by default.
//! assert!(compiled.pass_index("upscale_fsr").is_some());
//! assert!(compiled.pass_index("upscale_xess_opt_in").is_none());
//! // Dependent dispatches got automatic barriers between them.
//! assert!(!compiled.barriers.is_empty());
//! ```

#![forbid(unsafe_code)]

pub mod error;
pub mod gi_cost;
pub mod gi_tier;
pub mod graph;
pub mod pass;
pub mod preset;
pub mod resource;

pub use error::{GraphError, Result};
pub use gi_cost::{
    select_gi_tier_measured, summarise_ms, summarise_samples, GiCalibratedCost, GiCostError,
    GiCostProvenance, GiCostSource, GiCostSummary, GiMeasuredCostTable, GiMeasuredSample,
    DEFAULT_MIN_SAMPLES,
};
pub use gi_tier::{
    estimate_gi_cost, select_gi_tier, select_gi_tier_with_cost_ms, GiCostEstimate, GiDebugSnapshot,
    GiDeviceCaps, GiDowngradeReason, GiSceneSize, GiSelection, GiSizing, GiSwitchEvent,
    GiSwitchReason, GiSwitcherConfig, GiTier, GiTierRequest, GiTierSwitcher, WorldGiPreference,
    SCREEN_SPACE_REFERENCE_MS,
};
pub use graph::{
    Barrier, CompileOptions, CompiledGraph, FrameGraph, HazardKind, PrewarmEntry, PrewarmPlan,
    ScheduleStep,
};
pub use pass::{ceil_div, dispatch_groups, PassDesc, PassKind, PrewarmPriority};
pub use preset::{standard_frame, FrameConfig, GiMode, UpscaleBackend};
pub use resource::{Access, ResourceDesc, ResourceId, ResourceKind, ResourceLifetime, ResourceUse};
