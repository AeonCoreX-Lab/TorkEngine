//! GPU layout contract for the Brixelizer-style two-level
//! radiance-cache GI compute port (`gpu/shaders/gi_brixel_*.glsl`,
//! executed by the RenderingDevice harness in
//! `gpu/tork_gpu_harness.gd`).
//!
//! Same discipline as `gpu_layout` (the cascade contract): this
//! module is the single source of truth for the packed layouts,
//! dispatch sizes and caps both sides share, everything is
//! vec4/int-granular std430 so the harness uploads with
//! `PackedFloat32Array`/`PackedInt32Array`, and a test asserts
//! the plan math against the CPU solver's structure.
//!
//! Buffers (slot = canonical brick slot, see `brick_map`):
//!
//! - **Brick index / atlas / list**: shared with the cascade
//!   port (`gpu_layout`), voxelised by `gi_voxelise.glsl`. The
//!   two GI tiers trace the same sparse SDF bricks.
//! - **Radiance cache**: `bricks * 64` vec4
//!   `(radiance.rgb, validity)` — `RadianceCache::pack_vec4s`.
//! - **Radiance accumulators**: `bricks * 64 * 4` i32 fixed-point
//!   `(r, g, b, count)` at [`CACHE_FIXED_SCALE`]. Injection
//!   atomically adds into these; the cache-update pass averages,
//!   temporally blends and clears them. Integer atomics are core
//!   GLSL/Vulkan on every target the engine ships to, unlike
//!   float atomics — the same reason the SH accumulators below
//!   are fixed-point.
//! - **SH irradiance cache**: two ping-pong buffers of
//!   `bricks * 9` vec4 — `IrradianceCache::pack_vec4s`.
//! - **SH accumulators**: `bricks * (9 * 3 + 1)` i32 fixed-point
//!   at [`SH_FIXED_SCALE`] plus a probe count. Probe projection
//!   atomically adds; irradiance update averages, blends with
//!   history, propagates from the previous buffer, clears.
//! - **Screen probes**: `probes * 2` vec4 info
//!   `(position.xyz, valid)`, `(normal.xyz, tile_index)` plus
//!   `probes * octa_res^2` vec4 incoming radiance.
//! - **Config**: 8 vec4, see [`BrixelGpuPlan::config_vec4s`].
//!
//! Pass order (barrier between dependent dispatches):
//! voxelise (on demand) -> inject -> cache update -> probe fill
//! -> probe project -> irradiance update -> resolve.
//!
//! Honest scope: this module packs and plans; it does not
//! dispatch. Proof level (SPIR-V / lavapipe / device) is stated
//! in `docs/gpu-wiring.md`, not claimed here.

use crate::brixel_gi::BrixelGiSettings;
use crate::gpu_layout::{GI_WORKGROUP, MAX_BRICKS};
use crate::irradiance_cache::IrradianceCache;
use crate::math::Vec3;
use crate::radiance_cache::{RadianceCache, CACHE_TEXELS};
use crate::sh::SH_COEFFS;

/// Fixed-point scale for radiance-cache injection accumulators.
/// Radiance up to ~64 with hundreds of samples per texel stays
/// far inside i32 (`64 * 256 * 4096 = 67M`).
pub const CACHE_FIXED_SCALE: f32 = 256.0;
/// Fixed-point scale for SH emission accumulators. SH
/// coefficients of a radiance field bounded by ~64 stay under
/// ~230 in magnitude; hundreds of probes per brick stay inside
/// i32 at this scale.
pub const SH_FIXED_SCALE: f32 = 256.0;
/// vec4s in the brixel config block.
pub const BRIXEL_CONFIG_VEC4S: usize = 8;
/// Screen-probe cap: bounds probe-ray memory
/// (`32768 * 64 * 16 B = 32 MiB` worst case; the harness tile
/// default keeps real frames far below it).
pub const MAX_SCREEN_PROBES: usize = 32_768;
/// Probe-ray cap across the whole dispatch.
pub const MAX_PROBE_RAYS: usize = 2_097_152;

/// Why a GPU brixel plan was rejected.
#[derive(Clone, Debug, PartialEq)]
pub enum BrixelPlanError {
    InvalidOctaRes { res: usize },
    InvalidProbeTile { tile: u32 },
    InvalidScreenSize,
    TooManyBricks { bricks: usize, cap: usize },
    TooManyProbes { probes: usize, cap: usize },
    TooManyProbeRays { rays: usize, cap: usize },
}

impl std::fmt::Display for BrixelPlanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BrixelPlanError::InvalidOctaRes { res } => {
                write!(f, "screen-probe octahedral resolution {res} outside 2..=16")
            }
            BrixelPlanError::InvalidProbeTile { tile } => {
                write!(f, "screen-probe tile {tile} outside 4..=64 pixels")
            }
            BrixelPlanError::InvalidScreenSize => {
                write!(f, "screen size must be non-zero")
            }
            BrixelPlanError::TooManyBricks { bricks, cap } => {
                write!(f, "brick grid needs {bricks} bricks, cap is {cap}")
            }
            BrixelPlanError::TooManyProbes { probes, cap } => {
                write!(f, "screen-probe grid needs {probes} probes, cap is {cap}")
            }
            BrixelPlanError::TooManyProbeRays { rays, cap } => {
                write!(f, "screen probes need {rays} rays, cap is {cap}")
            }
        }
    }
}

impl std::error::Error for BrixelPlanError {}

/// Full GPU plan for one brixel GI configuration: geometry,
/// buffer sizes and per-pass dispatch groups.
#[derive(Clone, Debug, PartialEq)]
pub struct BrixelGpuPlan {
    pub settings: BrixelGiSettings,
    pub brick_origin: Vec3,
    pub brick_voxel_size: f32,
    pub brick_dims: [usize; 3],
    pub narrow_band: f32,
    pub allocated_bricks: usize,
    /// Screen size the probe grid tiles over (internal res).
    pub screen_size: [u32; 2],
    /// Pixels per screen-probe tile edge.
    pub probe_tile: u32,
    /// Probe grid dimensions (tiles across, tiles down).
    pub probe_dims: [u32; 2],
}

impl BrixelGpuPlan {
    #[allow(clippy::too_many_arguments)] // flat parameter list mirrors the shader/config contract
    pub fn new(
        settings: BrixelGiSettings,
        brick_origin: Vec3,
        brick_voxel_size: f32,
        brick_dims: [usize; 3],
        narrow_band: f32,
        allocated_bricks: usize,
        screen_size: [u32; 2],
        probe_tile: u32,
    ) -> Result<Self, BrixelPlanError> {
        let res = settings.probe.octa_res;
        if !(2..=16).contains(&res) {
            return Err(BrixelPlanError::InvalidOctaRes { res });
        }
        if !(4..=64).contains(&probe_tile) {
            return Err(BrixelPlanError::InvalidProbeTile { tile: probe_tile });
        }
        if screen_size[0] == 0 || screen_size[1] == 0 {
            return Err(BrixelPlanError::InvalidScreenSize);
        }
        let total_bricks = brick_dims[0] * brick_dims[1] * brick_dims[2];
        if total_bricks > MAX_BRICKS || allocated_bricks > MAX_BRICKS {
            return Err(BrixelPlanError::TooManyBricks {
                bricks: total_bricks.max(allocated_bricks),
                cap: MAX_BRICKS,
            });
        }
        let probe_dims = [
            screen_size[0].div_ceil(probe_tile),
            screen_size[1].div_ceil(probe_tile),
        ];
        let probes = probe_dims[0] as usize * probe_dims[1] as usize;
        if probes > MAX_SCREEN_PROBES {
            return Err(BrixelPlanError::TooManyProbes {
                probes,
                cap: MAX_SCREEN_PROBES,
            });
        }
        let rays = probes * res * res;
        if rays > MAX_PROBE_RAYS {
            return Err(BrixelPlanError::TooManyProbeRays {
                rays,
                cap: MAX_PROBE_RAYS,
            });
        }
        Ok(Self {
            settings,
            brick_origin,
            brick_voxel_size,
            brick_dims,
            narrow_band,
            allocated_bricks,
            screen_size,
            probe_tile,
            probe_dims,
        })
    }

    pub fn probe_count(&self) -> usize {
        self.probe_dims[0] as usize * self.probe_dims[1] as usize
    }
    pub fn probe_ray_count(&self) -> usize {
        self.probe_count() * self.settings.probe.octa_res * self.settings.probe.octa_res
    }
    pub fn radiance_cache_bytes(&self) -> usize {
        self.allocated_bricks * CACHE_TEXELS * 16
    }
    pub fn radiance_accum_bytes(&self) -> usize {
        self.allocated_bricks * CACHE_TEXELS * 4 * 4
    }
    pub fn sh_cache_bytes(&self) -> usize {
        self.allocated_bricks * SH_COEFFS * 16
    }
    pub fn sh_accum_bytes(&self) -> usize {
        self.allocated_bricks * (SH_COEFFS * 3 + 1) * 4
    }
    pub fn probe_info_bytes(&self) -> usize {
        self.probe_count() * 2 * 16
    }
    pub fn probe_ray_bytes(&self) -> usize {
        self.probe_ray_count() * 16
    }
    /// Total persistent GPU bytes for the tier (excluding the
    /// shared brick atlas/index and the GI output texture).
    pub fn total_bytes(&self) -> usize {
        self.radiance_cache_bytes()
            + self.radiance_accum_bytes()
            + 2 * self.sh_cache_bytes()
            + self.sh_accum_bytes()
            + self.probe_info_bytes()
            + self.probe_ray_bytes()
    }

    fn groups_1d(items: usize) -> u32 {
        (items as u32).div_ceil(GI_WORKGROUP).max(1)
    }
    /// Injection dispatch: one invocation per 4x4 screen tile.
    pub fn inject_groups(&self) -> [u32; 2] {
        [
            self.screen_size[0].div_ceil(4).div_ceil(8).max(1),
            self.screen_size[1].div_ceil(4).div_ceil(8).max(1),
        ]
    }
    /// Cache update: one invocation per radiance texel.
    pub fn cache_update_groups(&self) -> u32 {
        Self::groups_1d(self.allocated_bricks * CACHE_TEXELS)
    }
    /// Probe fill: one invocation per probe ray.
    pub fn probe_fill_groups(&self) -> u32 {
        Self::groups_1d(self.probe_ray_count())
    }
    /// Probe project: one invocation per probe.
    pub fn probe_project_groups(&self) -> u32 {
        Self::groups_1d(self.probe_count())
    }
    /// Irradiance update: one invocation per allocated brick.
    pub fn irradiance_update_groups(&self) -> u32 {
        Self::groups_1d(self.allocated_bricks)
    }

    /// Config block uploaded to every brixel shader:
    ///
    /// ```text
    /// 0 brick_origin.xyz,      voxel_size
    /// 1 brick_dims.xyz,        narrow_band
    /// 2 background.rgb,        max_distance
    /// 3 octa_res, probe_dims.x, probe_dims.y, probe_tile
    /// 4 cache_blend, cache_decay, irradiance_hysteresis,
    ///   irradiance_decay
    /// 5 propagate_fill, propagate_smoothing, ray_pushoff,
    ///   allocated_bricks
    /// 6 screen_size.x, screen_size.y, cache_fixed_scale,
    ///   sh_fixed_scale
    /// 7 hit_epsilon, max_trace_steps, specular_strength,
    ///   intensity
    /// ```
    /// Counts travel as floats (exact below 2^24; caps keep
    /// them far below), matching the cascade config convention.
    pub fn config_vec4s(
        &self,
        specular_strength: f32,
        intensity: f32,
    ) -> [[f32; 4]; BRIXEL_CONFIG_VEC4S] {
        let s = &self.settings;
        let pushoff = if s.probe.ray_pushoff > 0.0 {
            s.probe.ray_pushoff
        } else {
            self.brick_voxel_size
        };
        [
            [
                self.brick_origin.x,
                self.brick_origin.y,
                self.brick_origin.z,
                self.brick_voxel_size,
            ],
            [
                self.brick_dims[0] as f32,
                self.brick_dims[1] as f32,
                self.brick_dims[2] as f32,
                self.narrow_band,
            ],
            [
                s.probe.background.x,
                s.probe.background.y,
                s.probe.background.z,
                s.probe.max_distance,
            ],
            [
                s.probe.octa_res as f32,
                self.probe_dims[0] as f32,
                self.probe_dims[1] as f32,
                self.probe_tile as f32,
            ],
            [
                s.cache_blend,
                s.cache_decay,
                s.irradiance_hysteresis,
                s.irradiance_decay,
            ],
            [
                s.propagate_fill,
                s.propagate_smoothing,
                pushoff,
                self.allocated_bricks as f32,
            ],
            [
                self.screen_size[0] as f32,
                self.screen_size[1] as f32,
                CACHE_FIXED_SCALE,
                SH_FIXED_SCALE,
            ],
            [
                self.brick_voxel_size * 0.5,
                128.0,
                specular_strength.clamp(0.0, 1.0),
                intensity.max(0.0),
            ],
        ]
    }
}

/// Pack both caches for upload (initial state / CPU->GPU seed).
/// Sizes must match the plan built from the same brick set;
/// asserted in tests.
pub fn pack_caches(
    radiance: &RadianceCache,
    irradiance: &IrradianceCache,
) -> (Vec<[f32; 4]>, Vec<[f32; 4]>) {
    (radiance.pack_vec4s(), irradiance.pack_vec4s())
}
