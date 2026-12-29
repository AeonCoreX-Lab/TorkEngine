//! Screen probes: the view-dependent half of the two-level
//! Brixelizer GI cache.
//!
//! Probes spawn on visible surfaces (one per screen tile in the
//! harness; explicit seeds in this CPU reference), each holding
//! incoming radiance on an 8x8 octahedral grid — the layout the
//! FidelityFX manual documents. Filling a probe sphere-traces
//! every octahedral direction through the sparse SDF brick grid;
//! a hit shades from the world radiance cache (level 1) blended
//! by confidence against a material fallback
//! (`emissive + albedo/pi * E_cache(hit)`, the same diffuse
//! bounce term the cascade solver uses, so an empty radiance
//! cache still produces correct first-bounce light from emissive
//! geometry), and a miss shades as background/sky. The filled
//! probe projects to L2 SH for emission into the irradiance
//! cache (level 2) and answers its own diffuse query directly.
//!
//! Why screen probes at all, when a world probe grid exists in
//! `cascade3`? Placement on visible surfaces is the leak
//! defence: a probe sits on the surface being lit, on the
//! correct side of thin geometry, where a world grid probe can
//! straddle a wall. The world caches behind them provide the
//! stability and off-screen coverage screen probes lack. That
//! pairing is the GI-1.0 two-level design.
//!
//! Own implementation from the published technique; no external
//! code. GPU twin: `gpu/shaders/gi_brixel_probe_fill.glsl`
//! (spawn + fill) and `gi_brixel_probe_project.glsl`.

use crate::brick::BrickGrid;
use crate::irradiance_cache::IrradianceCache;
use crate::math::Vec3;
use crate::octa::octa_direction;
use crate::radiance_cache::RadianceCache;
use crate::sh::ShCoeffs;
use crate::trace::sphere_trace;

/// Default octahedral resolution per screen probe (8x8 = 64
/// rays, the documented FidelityFX screen-probe layout).
pub const SCREEN_PROBE_OCTA_RES: usize = 8;

/// How screen probes are filled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenProbeSettings {
    /// Octahedral grid edge (rays = res^2). 8 = 64 rays.
    pub octa_res: usize,
    /// Ray length cap in world units; misses beyond it are sky.
    pub max_distance: f32,
    /// Origin offset along the surface normal. `<= 0` selects
    /// one SDF voxel, which keeps grazing rays from immediately
    /// re-hitting their own surface.
    pub ray_pushoff: f32,
    /// Background (sky) radiance for missed rays.
    pub background: Vec3,
}

impl Default for ScreenProbeSettings {
    fn default() -> Self {
        Self {
            octa_res: SCREEN_PROBE_OCTA_RES,
            max_distance: 32.0,
            ray_pushoff: 0.0,
            background: Vec3::splat(0.02),
        }
    }
}

/// One filled screen probe.
#[derive(Clone, Debug, PartialEq)]
pub struct ScreenProbe {
    pub position: Vec3,
    pub normal: Vec3,
    /// False for degenerate seeds (non-finite, zero normal):
    /// radiance is background and the probe must not be emitted.
    pub valid: bool,
    /// Incoming radiance per octahedral texel, row-major.
    pub radiance: Vec<Vec3>,
    /// L2 SH projection of `radiance`.
    pub sh: ShCoeffs,
}

impl ScreenProbe {
    /// Diffuse irradiance at the probe's own surface, from its
    /// SH projection (exact `pi * L` for a constant field).
    pub fn irradiance(&self) -> Vec3 {
        self.sh.evaluate_irradiance(self.normal)
    }

    /// Mean incoming radiance over the sphere (stats/debug).
    pub fn mean_radiance(&self) -> Vec3 {
        self.sh.mean_radiance()
    }
}

/// Fill outcome counters (cost + shading-source evidence).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FillStats {
    pub probes: usize,
    pub valid_probes: usize,
    pub rays: usize,
    pub hits: usize,
    pub misses: usize,
    /// Hits whose shading came mostly from the radiance cache
    /// (confidence >= 0.5).
    pub cache_shaded: usize,
    /// Hits shaded mostly by the material fallback.
    pub material_shaded: usize,
    /// Total sphere-trace steps (the real fill cost driver).
    pub trace_steps: u64,
}

/// Shade one SDF hit: radiance cache blended by confidence
/// against the material fallback. Shared by probe fill and the
/// specular trace so both cache levels shade identically.
#[allow(clippy::too_many_arguments)] // flat parameter list mirrors the shader/config contract
pub fn shade_hit(
    hit_point: Vec3,
    hit_normal: Vec3,
    albedo: Vec3,
    emissive: Vec3,
    radiance_cache: &RadianceCache,
    irradiance_cache: Option<&IrradianceCache>,
    background: Vec3,
    pushoff: f32,
) -> (Vec3, f32) {
    let sample_point = hit_point + hit_normal * pushoff;
    let irradiance = match irradiance_cache {
        Some(cache) => cache.sample_irradiance(sample_point, hit_normal, background),
        None => background.clamp_min(0.0) * std::f32::consts::PI,
    };
    let fallback = emissive.clamp_min(0.0)
        + albedo.clamp_min(0.0).component_mul(irradiance) * (1.0 / std::f32::consts::PI);
    match radiance_cache.sample_with_confidence(sample_point) {
        Some((cached, confidence)) => (fallback + (cached - fallback) * confidence, confidence),
        None => (fallback, 0.0),
    }
}

/// Fill screen probes at explicit surface seeds
/// `(position, normal)` — the harness derives seeds from depth
/// tiles; tests and tools pass them directly. Deterministic:
/// same grid, caches and seeds give bitwise-identical probes.
pub fn fill_screen_probes(
    seeds: &[(Vec3, Vec3)],
    grid: &BrickGrid,
    radiance_cache: &RadianceCache,
    irradiance_cache: Option<&IrradianceCache>,
    settings: &ScreenProbeSettings,
) -> (Vec<ScreenProbe>, FillStats) {
    let res = settings.octa_res.clamp(2, 16);
    let pushoff = if settings.ray_pushoff > 0.0 {
        settings.ray_pushoff
    } else {
        grid.voxel_size()
    };
    let background = settings.background.clamp_min(0.0);
    let mut stats = FillStats {
        probes: seeds.len(),
        ..FillStats::default()
    };
    let mut probes = Vec::with_capacity(seeds.len());
    for (position, normal) in seeds {
        let finite = position.x.is_finite()
            && position.y.is_finite()
            && position.z.is_finite()
            && normal.x.is_finite()
            && normal.y.is_finite()
            && normal.z.is_finite();
        let normal = normal.normalized();
        if !finite || normal == Vec3::ZERO {
            probes.push(ScreenProbe {
                position: *position,
                normal,
                valid: false,
                radiance: vec![background; res * res],
                sh: ShCoeffs::constant(background),
            });
            continue;
        }
        stats.valid_probes += 1;
        let origin = *position + normal * pushoff;
        let mut radiance = Vec::with_capacity(res * res);
        for j in 0..res {
            for i in 0..res {
                let dir = octa_direction(i, j, res);
                stats.rays += 1;
                match sphere_trace(grid, origin, dir, settings.max_distance) {
                    Some(hit) => {
                        stats.hits += 1;
                        stats.trace_steps += hit.steps as u64;
                        let (shaded, confidence) = shade_hit(
                            hit.point,
                            hit.normal,
                            hit.albedo,
                            hit.emissive,
                            radiance_cache,
                            irradiance_cache,
                            background,
                            pushoff,
                        );
                        if confidence >= 0.5 {
                            stats.cache_shaded += 1;
                        } else {
                            stats.material_shaded += 1;
                        }
                        radiance.push(shaded);
                    }
                    None => {
                        stats.misses += 1;
                        radiance.push(background);
                    }
                }
            }
        }
        let sh = ShCoeffs::project_octa(&radiance, res);
        probes.push(ScreenProbe {
            position: *position,
            normal,
            valid: true,
            radiance,
            sh,
        });
    }
    (probes, stats)
}
