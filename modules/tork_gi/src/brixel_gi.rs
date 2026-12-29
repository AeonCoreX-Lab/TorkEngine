//! Brixelizer-style two-level radiance-cache GI: the solver that
//! ties the sparse SDF brick grid, the world radiance cache
//! (level 1), screen probes and the SH irradiance cache
//! (level 2) into one per-frame update.
//!
//! Frame order follows the published FidelityFX Brixelizer GI /
//! GI-1.0 pipeline, reimplemented in this module's own modular
//! structure (no external code, no SDK dependency):
//!
//! 1. **Inject** the previous frame's lit output into the
//!    radiance cache at world positions (direct-only = one
//!    bounce; composited = multi-bounce feedback).
//! 2. **Spawn + fill screen probes** on visible surfaces:
//!    8x8 octahedral rays sphere-traced through the SDF bricks,
//!    hits shaded from the radiance cache (material fallback by
//!    confidence), misses as sky.
//! 3. **Project + emit**: probe radiance projects to L2 SH and
//!    emits into the irradiance cache at the probe's brick,
//!    temporally blended with hysteresis.
//! 4. **Propagate** SH into neighbouring bricks so off-screen /
//!    disoccluded bricks answer resolve queries too.
//! 5. **Resolve** diffuse from the irradiance cache convolved
//!    with the surface normal; specular traces the mirror ray
//!    through the bricks and shades the hit the same way.
//!
//! This is a GI *tier* beside the radiance-cascade solver, not a
//! replacement: cascades give a view-independent field with
//! interval-exact merging; this tier gives screen-probe leak
//! resistance plus cache stability at a cost that scales with
//! screen tiles and allocated bricks. `tork_gpu::GiMode` selects
//! between them at runtime.
//!
//! Honest limits: one SH record per brick leaks across geometry
//! thinner than a brick in the *cache* term (screen probes
//! themselves do not); specular is a single mirror ray (no cone
//! tracing, roughness only attenuates); radiance-cache texels
//! store outgoing radiance without direction, so glossy
//! transport through the cache is diffuse-approximated; dynamic
//! geometry needs the brick grid rebuilt and `sync_to_grid`
//! called (preserved bricks keep their cache, removed bricks
//! drop it). GPU proof level is stated in `docs/gpu-wiring.md`.

use crate::brick::BrickGrid;
use crate::irradiance_cache::{EmitStats, IrradianceCache};
use crate::math::Vec3;
use crate::radiance_cache::{InjectStats, RadianceCache, RadianceSample};
use crate::screen_probe::{
    fill_screen_probes, shade_hit, FillStats, ScreenProbe, ScreenProbeSettings,
};
use crate::trace::sphere_trace;

/// Tunables for [`BrixelGi`]. Defaults mirror the documented
/// FidelityFX structure (8x8 screen probes, 4^3 radiance texels
/// per brick) with hysteresis in the DDGI-reported range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrixelGiSettings {
    pub probe: ScreenProbeSettings,
    /// Radiance-cache injection blend per frame (temporal
    /// smoothing of injected radiance).
    pub cache_blend: f32,
    /// Radiance-cache validity decay per frame.
    pub cache_decay: f32,
    /// Irradiance-cache history weight on emit.
    pub irradiance_hysteresis: f32,
    /// Irradiance-cache validity decay per frame.
    pub irradiance_decay: f32,
    /// SH propagation fill strength for low-validity bricks.
    pub propagate_fill: f32,
    /// SH propagation smoothing for confident bricks.
    pub propagate_smoothing: f32,
}

impl Default for BrixelGiSettings {
    fn default() -> Self {
        Self {
            probe: ScreenProbeSettings::default(),
            cache_blend: 0.5,
            cache_decay: 0.98,
            irradiance_hysteresis: 0.85,
            irradiance_decay: 0.995,
            propagate_fill: 0.5,
            propagate_smoothing: 0.05,
        }
    }
}

/// Why settings were rejected.
#[derive(Clone, Debug, PartialEq)]
pub enum BrixelGiError {
    InvalidOctaRes { res: usize },
    InvalidValue { field: &'static str, value: f32 },
    InvalidBackground,
}

impl std::fmt::Display for BrixelGiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BrixelGiError::InvalidOctaRes { res } => {
                write!(f, "screen-probe octahedral resolution {res} outside 2..=16")
            }
            BrixelGiError::InvalidValue { field, value } => {
                write!(f, "invalid {field}: {value}")
            }
            BrixelGiError::InvalidBackground => {
                write!(f, "background radiance must be finite and non-negative")
            }
        }
    }
}

impl std::error::Error for BrixelGiError {}

impl BrixelGiSettings {
    pub fn validate(&self) -> Result<(), BrixelGiError> {
        if !(2..=16).contains(&self.probe.octa_res) {
            return Err(BrixelGiError::InvalidOctaRes {
                res: self.probe.octa_res,
            });
        }
        for (field, value, lo, hi) in [
            ("max_distance", self.probe.max_distance, 0.01, 10_000.0),
            ("cache_blend", self.cache_blend, 0.01, 1.0),
            ("cache_decay", self.cache_decay, 0.0, 1.0),
            (
                "irradiance_hysteresis",
                self.irradiance_hysteresis,
                0.0,
                0.98,
            ),
            ("irradiance_decay", self.irradiance_decay, 0.0, 1.0),
            ("propagate_fill", self.propagate_fill, 0.0, 1.0),
            ("propagate_smoothing", self.propagate_smoothing, 0.0, 1.0),
        ] {
            if !value.is_finite() || value < lo || value > hi {
                return Err(BrixelGiError::InvalidValue { field, value });
            }
        }
        let bg = self.probe.background;
        if !(bg.x.is_finite() && bg.y.is_finite() && bg.z.is_finite())
            || bg.x < 0.0
            || bg.y < 0.0
            || bg.z < 0.0
        {
            return Err(BrixelGiError::InvalidBackground);
        }
        Ok(())
    }
}

/// Per-frame evidence: what each stage actually did.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BrixelFrameStats {
    pub frame: u64,
    pub inject: InjectStats,
    pub fill: FillStats,
    pub emit: EmitStats,
    /// Mean probe irradiance luminance (valid probes).
    pub mean_probe_irradiance: f32,
    pub radiance_valid_texels: usize,
    pub irradiance_valid_bricks: usize,
}

/// The two-level cache GI solver state.
#[derive(Clone, Debug)]
pub struct BrixelGi {
    settings: BrixelGiSettings,
    radiance: RadianceCache,
    irradiance: IrradianceCache,
    probes: Vec<ScreenProbe>,
    frame: u64,
}

impl BrixelGi {
    pub fn new(grid: &BrickGrid, settings: BrixelGiSettings) -> Result<Self, BrixelGiError> {
        settings.validate()?;
        Ok(Self {
            settings,
            radiance: RadianceCache::from_grid(grid),
            irradiance: IrradianceCache::from_grid(grid),
            probes: Vec::new(),
            frame: 0,
        })
    }

    pub fn settings(&self) -> &BrixelGiSettings {
        &self.settings
    }
    pub fn radiance_cache(&self) -> &RadianceCache {
        &self.radiance
    }
    pub fn irradiance_cache(&self) -> &IrradianceCache {
        &self.irradiance
    }
    /// Probes filled by the most recent update.
    pub fn probes(&self) -> &[ScreenProbe] {
        &self.probes
    }
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// Reconcile both caches with a rebuilt brick grid (dynamic
    /// geometry): surviving bricks keep their cached light.
    pub fn sync_to_grid(&mut self, grid: &BrickGrid) {
        self.radiance.sync_to_grid(grid);
        self.irradiance.sync_to_grid(grid);
    }

    /// Drop all cached light (scene cut, teleport, lighting
    /// switch): next update starts from material fallback + sky.
    pub fn reset(&mut self) {
        self.radiance.clear_all();
        self.irradiance.clear_all();
        self.probes.clear();
        self.frame = 0;
    }

    /// One frame: decay, inject previous-frame radiance, fill
    /// screen probes at `seeds`, emit their SH into the
    /// irradiance cache, propagate. `grid` must be the grid the
    /// caches were built/synced from.
    pub fn update(
        &mut self,
        grid: &BrickGrid,
        injections: &[RadianceSample],
        seeds: &[(Vec3, Vec3)],
    ) -> BrixelFrameStats {
        self.frame += 1;
        self.radiance.decay(self.settings.cache_decay);
        self.irradiance.decay(self.settings.irradiance_decay);
        let inject = self.radiance.inject(injections, self.settings.cache_blend);
        let (probes, fill) = fill_screen_probes(
            seeds,
            grid,
            &self.radiance,
            Some(&self.irradiance),
            &self.settings.probe,
        );
        let emit_input: Vec<(Vec3, crate::sh::ShCoeffs)> = probes
            .iter()
            .filter(|probe| probe.valid)
            .map(|probe| (probe.position, probe.sh))
            .collect();
        let emit = self
            .irradiance
            .emit(&emit_input, self.settings.irradiance_hysteresis);
        self.irradiance.propagate(
            self.settings.propagate_fill,
            self.settings.propagate_smoothing,
        );
        let valid: Vec<&ScreenProbe> = probes.iter().filter(|p| p.valid).collect();
        let mean_probe_irradiance = if valid.is_empty() {
            0.0
        } else {
            valid
                .iter()
                .map(|p| p.irradiance().luminance())
                .sum::<f32>()
                / valid.len() as f32
        };
        self.probes = probes;
        BrixelFrameStats {
            frame: self.frame,
            inject,
            fill,
            emit,
            mean_probe_irradiance,
            radiance_valid_texels: self.radiance.valid_texels(0.05),
            irradiance_valid_bricks: self.irradiance.valid_bricks(0.05),
        }
    }

    /// Diffuse irradiance `E` at a surface point from the SH
    /// cache (sky fallback where uncached).
    pub fn sample_irradiance(&self, point: Vec3, normal: Vec3) -> Vec3 {
        self.irradiance
            .sample_irradiance(point, normal, self.settings.probe.background)
    }

    /// Diffuse GI term in the harness convention: `E / pi *
    /// intensity`, ready to add to direct lighting scaled by
    /// albedo (the postfx composite convention the other GI
    /// tiers already use).
    pub fn resolve_diffuse(&self, point: Vec3, normal: Vec3, intensity: f32) -> Vec3 {
        self.sample_irradiance(point, normal) * (intensity.max(0.0) / std::f32::consts::PI)
    }

    /// Specular GI: trace the mirror ray through the SDF bricks
    /// and shade the hit from the radiance cache / material
    /// fallback; a miss returns background. Single ray — no cone
    /// tracing — so `roughness` only attenuates the term
    /// (`(1 - roughness)^2`); rough surfaces should blend toward
    /// the diffuse term, as the harness resolve does.
    pub fn trace_specular(
        &self,
        grid: &BrickGrid,
        point: Vec3,
        normal: Vec3,
        view_dir: Vec3,
        roughness: f32,
    ) -> Vec3 {
        let normal = normal.normalized();
        let view = view_dir.normalized();
        if normal == Vec3::ZERO || view == Vec3::ZERO {
            return self.settings.probe.background;
        }
        // view_dir points from surface to camera; reflect it.
        let reflect = normal * (2.0 * normal.dot(view)) - view;
        let pushoff = if self.settings.probe.ray_pushoff > 0.0 {
            self.settings.probe.ray_pushoff
        } else {
            grid.voxel_size()
        };
        let attenuation = (1.0 - roughness.clamp(0.0, 1.0)).powi(2);
        match sphere_trace(
            grid,
            point + normal * pushoff,
            reflect,
            self.settings.probe.max_distance,
        ) {
            Some(hit) => {
                let (shaded, _) = shade_hit(
                    hit.point,
                    hit.normal,
                    hit.albedo,
                    hit.emissive,
                    &self.radiance,
                    Some(&self.irradiance),
                    self.settings.probe.background,
                    pushoff,
                );
                shaded * attenuation
            }
            None => self.settings.probe.background * attenuation,
        }
    }
}
