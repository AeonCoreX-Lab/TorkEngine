//! 3D radiance cascades: probe grids in space, octahedral rays in
//! angle, distance intervals merged top-down.
//!
//! Scaling per level (the penumbra condition in 3D, after Sannikov
//! 2023): probe spacing doubles (1/8 the probes), octahedral
//! resolution doubles per axis (4x the rays per probe), and the
//! traced interval doubles in length. Each level therefore holds
//! half the rays of the level below, and total storage is under 2x
//! level 0 no matter how many levels reach into the far field.
//! Level `l` traces `[(2^l - 1) * L, (2^(l+1) - 1) * L]` (`L` =
//! base interval), so intervals tile `[0, (2^levels - 1) * L]` with
//! no gaps and no double-counted light.
//!
//! Merging is top-down through [`RayInterval`] composition. Two
//! modes (see [`MergeMode`]): plain trilinear sampling of the upper
//! level, or the trilinear fix — slanted segment traces to each of
//! the 8 surrounding upper probes, merged per-neighbour before
//! averaging, the 3D analogue of the bilinear fix (Osborne &
//! Sannikov 2024, Appendix A).
//!
//! Probes that land inside geometry are relocated along the SDF
//! gradient to just outside the surface when that move is short
//! (within half the probe spacing), and deactivated otherwise —
//! the classification/relocation idea from production probe GI
//! (Majercik et al., DDGI, JCGT 2019; production scaling, JCGT
//! 2021), adapted to a cascade grid. Sampling renormalises
//! trilinear weights over active probes only, so a deactivated
//! probe does not darken its cell; a cell with no active probe
//! samples as background.
//!
//! Diffuse bounce: a hit's outgoing radiance is
//! `emissive + albedo/pi * E_prev(hit)`, where `E_prev` is the
//! irradiance field of the previous solver iteration (passed in as
//! `bounce_source`). One build is therefore one radiosity-style
//! fixed-point sweep; iterating it (see `solver`) converges to
//! multi-bounce GI when effective reflectance is below 1.
//!
//! Own modular Rust implementation from the published methods; no
//! external code is used.

use crate::interval::{MergeMode, RayInterval};
use crate::math::{lerp3, Vec3};
use crate::octa::{octa_bilinear, octa_children, octa_direction};
use crate::scene3::{IntervalScene, SceneHit};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cascade3Settings {
    pub bounds_min: Vec3,
    pub bounds_max: Vec3,
    pub levels: usize,
    /// Probe spacing of level 0 in world units (doubles per level).
    pub base_spacing: f32,
    /// Octahedral grid resolution of level 0 (doubles per level;
    /// rays per probe = res^2, so 4 = 16 rays, then 64, 256, ...).
    pub base_octa_res: usize,
    /// Interval length of level 0 (doubles per level).
    pub base_interval: f32,
    /// Radiance arriving from beyond the farthest interval.
    pub background: Vec3,
    pub merge_mode: MergeMode,
    /// Scale on the diffuse bounce term (0 disables bounce even
    /// when a bounce source is supplied; 1 is physical).
    pub bounce_strength: f32,
    /// Offset along the hit normal when sampling the bounce source,
    /// to keep the sample point off the surface. `<= 0` selects
    /// a quarter of the level-0 spacing.
    pub normal_bias: f32,
    /// Relocate probes buried in geometry (see module docs).
    pub relocate_probes: bool,
}

impl Default for Cascade3Settings {
    fn default() -> Self {
        Self {
            bounds_min: Vec3::splat(-4.0),
            bounds_max: Vec3::splat(4.0),
            levels: 4,
            base_spacing: 0.5,
            base_octa_res: 4,
            base_interval: 0.5,
            background: Vec3::ZERO,
            merge_mode: MergeMode::Plain,
            bounce_strength: 1.0,
            normal_bias: 0.0,
            relocate_probes: true,
        }
    }
}

impl Cascade3Settings {
    fn sanitised(mut self) -> Self {
        self.levels = self.levels.clamp(1, 12);
        self.base_spacing = self.base_spacing.max(1e-4);
        self.base_octa_res = self.base_octa_res.clamp(2, 32);
        self.base_interval = self.base_interval.max(1e-4);
        self.bounce_strength = self.bounce_strength.clamp(0.0, 1.0);
        if self.normal_bias <= 0.0 {
            self.normal_bias = self.base_spacing * 0.25;
        }
        self
    }

    /// Distance interval traced by level `l`: tiles with neighbours.
    pub fn interval_of(&self, level: usize) -> (f32, f32) {
        let scale = (1usize << level) as f32;
        (
            (scale - 1.0) * self.base_interval,
            (2.0 * scale - 1.0) * self.base_interval,
        )
    }
}

/// One probe: grid position (after relocation), activity, and its
/// merged rays (radiance already includes every upper cascade and
/// the background behind its interval).
#[derive(Clone, Debug)]
pub struct Probe3 {
    pub position: Vec3,
    /// False when buried in geometry beyond relocation reach.
    /// Inactive probes are excluded from sampling weights.
    pub active: bool,
    /// True when relocation moved this probe off its grid point.
    pub relocated: bool,
    pub rays: Vec<RayInterval>,
}

#[derive(Clone, Debug)]
pub struct Cascade3Level {
    pub spacing: f32,
    pub octa_res: usize,
    pub interval: (f32, f32),
    pub dims: [usize; 3],
    /// Row-major probes, x fastest.
    pub probes: Vec<Probe3>,
}

impl Cascade3Level {
    pub fn probe_count(&self) -> usize {
        self.dims[0] * self.dims[1] * self.dims[2]
    }
    pub fn directions(&self) -> usize {
        self.octa_res * self.octa_res
    }
    pub fn ray_count(&self) -> usize {
        self.probe_count() * self.directions()
    }
    pub fn active_probes(&self) -> usize {
        self.probes.iter().filter(|p| p.active).count()
    }
    fn probe(&self, x: usize, y: usize, z: usize) -> &Probe3 {
        &self.probes[(z * self.dims[1] + y) * self.dims[0] + x]
    }
}

/// A built 3D cascade hierarchy: merged radiance field ready to
/// sample. Immutable; the temporal solver (`solver`) owns history
/// and blending between successive builds.
#[derive(Clone, Debug)]
pub struct RadianceCascades3D {
    settings: Cascade3Settings,
    levels: Vec<Cascade3Level>,
}

impl RadianceCascades3D {
    /// Build all levels against `scene`, merging top-down.
    /// `bounce_source`, when given, is the previous iteration's
    /// field used to shade diffuse hits (multi-bounce feedback);
    /// `None` gives emissive + background only (first bounce).
    pub fn build(
        scene: &dyn IntervalScene,
        settings: Cascade3Settings,
        bounce_source: Option<&RadianceCascades3D>,
    ) -> Self {
        let settings = settings.sanitised();
        let size = settings.bounds_max - settings.bounds_min;
        let mut levels: Vec<Cascade3Level> = Vec::with_capacity(settings.levels);

        for l in 0..settings.levels {
            let scale = (1usize << l) as f32;
            let spacing = settings.base_spacing * scale;
            let octa_res = settings.base_octa_res << l;
            let dims = [
                ((size.x / spacing).floor() as usize + 1).max(1),
                ((size.y / spacing).floor() as usize + 1).max(1),
                ((size.z / spacing).floor() as usize + 1).max(1),
            ];
            let mut probes = Vec::with_capacity(dims[0] * dims[1] * dims[2]);
            for z in 0..dims[2] {
                for y in 0..dims[1] {
                    for x in 0..dims[0] {
                        let grid_pos = settings.bounds_min
                            + Vec3::new(x as f32, y as f32, z as f32) * spacing;
                        let (position, active, relocated) =
                            classify_probe(scene, grid_pos, spacing, settings.relocate_probes);
                        probes.push(Probe3 {
                            position,
                            active,
                            relocated,
                            rays: vec![RayInterval::EMPTY; octa_res * octa_res],
                        });
                    }
                }
            }
            levels.push(Cascade3Level {
                spacing,
                octa_res,
                interval: settings.interval_of(l),
                dims,
                probes,
            });
        }

        // Top-down: when level l is traced, level l+1 already holds
        // merged intervals covering everything beyond l's band.
        for l in (0..settings.levels).rev() {
            let (t_min, t_max) = levels[l].interval;
            let res = levels[l].octa_res;
            let dims = levels[l].dims;
            for pz in 0..dims[2] {
                for py in 0..dims[1] {
                    for px in 0..dims[0] {
                        let probe_idx = (pz * dims[1] + py) * dims[0] + px;
                        if !levels[l].probes[probe_idx].active {
                            continue;
                        }
                        let pos = levels[l].probes[probe_idx].position;
                        for j in 0..res {
                            for i in 0..res {
                                let dir = octa_direction(i, j, res);
                                let merged = if l + 1 == settings.levels {
                                    // Top level merges against background.
                                    let own = trace_shaded(
                                        scene, &settings, bounce_source, pos, dir, t_min, t_max,
                                    );
                                    own.merge(RayInterval::background(settings.background))
                                } else {
                                    match settings.merge_mode {
                                        MergeMode::Plain => {
                                            let own = trace_shaded(
                                                scene, &settings, bounce_source, pos, dir, t_min,
                                                t_max,
                                            );
                                            let far = sample_level_children(
                                                &settings,
                                                &levels[l + 1],
                                                pos,
                                                i,
                                                j,
                                                res,
                                            );
                                            own.merge(far)
                                        }
                                        MergeMode::TrilinearFix => merge_fix(
                                            scene,
                                            &settings,
                                            bounce_source,
                                            &levels[l + 1],
                                            pos,
                                            dir,
                                            i,
                                            j,
                                            res,
                                            t_min,
                                            t_max,
                                        ),
                                    }
                                };
                                levels[l].probes[probe_idx].rays[j * res + i] = merged;
                            }
                        }
                    }
                }
            }
        }

        Self { settings, levels }
    }

    pub fn settings(&self) -> Cascade3Settings {
        self.settings
    }
    pub fn levels(&self) -> &[Cascade3Level] {
        &self.levels
    }
    pub fn total_rays(&self) -> usize {
        self.levels.iter().map(|l| l.ray_count()).sum()
    }
    pub fn total_probes(&self) -> usize {
        self.levels.iter().map(|l| l.probe_count()).sum()
    }
    /// Farthest distance any cascade interval reaches.
    pub fn max_reach(&self) -> f32 {
        self.levels.last().map_or(0.0, |l| l.interval.1)
    }
    /// Approximate heap bytes: per ray radiance (12) + transmittance
    /// (4), per probe position/flags (~16). Excludes Vec overhead.
    pub fn memory_bytes(&self) -> usize {
        self.total_rays() * 16 + self.total_probes() * 16
    }

    /// Merged radiance arriving at `point` from direction `dir`
    /// (level 0, trilinear in space over active probes, bilinear in
    /// octahedral angle).
    pub fn sample_radiance(&self, point: Vec3, dir: Vec3) -> Vec3 {
        let level = &self.levels[0];
        let weights = octa_bilinear(dir, level.octa_res);
        let mut sum = Vec3::ZERO;
        for (idx, w) in weights {
            if w > 0.0 {
                sum = sum + self.sample_level_ray(level, point, idx) * w;
            }
        }
        sum
    }

    /// Cosine-weighted irradiance at `point` for a surface with
    /// `normal`: `E = pi * sum(w_i L_i) / sum(w_i)` over level-0
    /// directions with `w_i = max(dot(dir_i, normal), 0)`, so a
    /// constant radiance field `L` yields exactly `pi * L`.
    pub fn sample_irradiance(&self, point: Vec3, normal: Vec3) -> Vec3 {
        let normal = normal.normalized();
        if normal == Vec3::ZERO {
            return self.sample_mean_radiance(point) * std::f32::consts::PI;
        }
        let level = &self.levels[0];
        let res = level.octa_res;
        let mut weighted = Vec3::ZERO;
        let mut weight_sum = 0.0f32;
        for j in 0..res {
            for i in 0..res {
                let dir = octa_direction(i, j, res);
                let w = dir.dot(normal).max(0.0);
                if w <= 0.0 {
                    continue;
                }
                weighted = weighted + self.sample_level_ray(level, point, j * res + i) * w;
                weight_sum += w;
            }
        }
        if weight_sum <= 0.0 {
            return Vec3::ZERO;
        }
        weighted * (std::f32::consts::PI / weight_sum)
    }

    /// Mean merged radiance over the full sphere at `point`
    /// (level 0). Direction-independent ambient term.
    pub fn sample_mean_radiance(&self, point: Vec3) -> Vec3 {
        let level = &self.levels[0];
        let mut sum = Vec3::ZERO;
        for idx in 0..level.directions() {
            sum = sum + self.sample_level_ray(level, point, idx);
        }
        sum * (1.0 / level.directions() as f32)
    }

    /// Trilinear sample of one ray index of `level` at `point`,
    /// renormalised over active probes; background when no active
    /// probe surrounds the point.
    fn sample_level_ray(&self, level: &Cascade3Level, point: Vec3, ray_idx: usize) -> Vec3 {
        let corners = trilinear_corners(&self.settings, level, point);
        let mut sum = Vec3::ZERO;
        let mut weight_sum = 0.0f32;
        for (probe, w) in corners {
            if w > 0.0 && probe.active {
                sum = sum + probe.rays[ray_idx].radiance * w;
                weight_sum += w;
            }
        }
        if weight_sum <= 1e-9 {
            return self.settings.background;
        }
        sum * (1.0 / weight_sum)
    }

    /// Blend `self` (fresh build) over `history` in place with
    /// per-ray adaptive hysteresis; returns (mean, max) absolute
    /// radiance change before blending. Used by the temporal
    /// solver; shapes must match (same settings) or history is
    /// ignored and the change reports the fresh field's magnitude.
    pub(crate) fn blend_history(
        &mut self,
        history: &RadianceCascades3D,
        hysteresis: f32,
        change_scale: f32,
    ) -> (f32, f32) {
        let same_shape = self.levels.len() == history.levels.len()
            && self
                .levels
                .iter()
                .zip(&history.levels)
                .all(|(a, b)| a.dims == b.dims && a.octa_res == b.octa_res);
        let mut delta_sum = 0.0f64;
        let mut delta_max = 0.0f32;
        let mut count = 0usize;
        for (l, level) in self.levels.iter_mut().enumerate() {
            for (p, probe) in level.probes.iter_mut().enumerate() {
                if !probe.active {
                    continue;
                }
                for (r, ray) in probe.rays.iter_mut().enumerate() {
                    let fresh = ray.radiance;
                    let old = if same_shape && history.levels[l].probes[p].active {
                        history.levels[l].probes[p].rays[r].radiance
                    } else {
                        fresh
                    };
                    let delta = (fresh - old).luminance().abs();
                    delta_sum += delta as f64;
                    delta_max = delta_max.max(delta);
                    count += 1;
                    // Adaptive hysteresis: a large change (light
                    // moved, occluder appeared) cuts history weight
                    // so the field responds in a few frames instead
                    // of lagging at the full hysteresis rate — the
                    // fast-convergence / large-change response idea
                    // from production DDGI (Majercik et al. 2021).
                    let h = if change_scale > 0.0 {
                        hysteresis * (-delta / change_scale).exp()
                    } else {
                        hysteresis
                    };
                    ray.radiance = lerp3(fresh, old, h.clamp(0.0, 0.98));
                }
            }
        }
        let mean = if count > 0 {
            (delta_sum / count as f64) as f32
        } else {
            0.0
        };
        (mean, delta_max)
    }
}

/// Classify a grid probe: active as-is in free space; relocated to
/// just outside the surface when buried shallowly; deactivated when
/// buried deeper than half the spacing (relocating further would
/// put it in a neighbour's cell and corrupt interpolation).
fn classify_probe(
    scene: &dyn IntervalScene,
    grid_pos: Vec3,
    spacing: f32,
    relocate: bool,
) -> (Vec3, bool, bool) {
    let d = scene.sdf(grid_pos);
    if d >= 0.0 {
        return (grid_pos, true, false);
    }
    if !relocate {
        return (grid_pos, false, false);
    }
    let depth = -d;
    if depth > spacing * 0.5 {
        return (grid_pos, false, false);
    }
    let normal = scene.gradient_normal(grid_pos);
    if normal == Vec3::ZERO {
        return (grid_pos, false, false);
    }
    let moved = grid_pos + normal * (depth + spacing * 0.05);
    if scene.sdf(moved) >= 0.0 {
        (moved, true, true)
    } else {
        (grid_pos, false, false)
    }
}

/// Shade one interval trace: opaque interval with the hit's outgoing
/// radiance, or empty interval on a miss.
fn trace_shaded(
    scene: &dyn IntervalScene,
    settings: &Cascade3Settings,
    bounce_source: Option<&RadianceCascades3D>,
    origin: Vec3,
    dir: Vec3,
    t_min: f32,
    t_max: f32,
) -> RayInterval {
    match scene.trace_interval(origin, dir, t_min, t_max) {
        Some(hit) => RayInterval::opaque(shade_hit(settings, bounce_source, &hit)),
        None => RayInterval::EMPTY,
    }
}

/// Outgoing radiance at a diffuse hit: emissive plus albedo bounce
/// of the previous iteration's irradiance field. Albedo is clamped
/// to [0, 1] per channel; convergence of the fixed-point iteration
/// needs effective reflectance below 1 (see `solver`).
fn shade_hit(
    settings: &Cascade3Settings,
    bounce_source: Option<&RadianceCascades3D>,
    hit: &SceneHit,
) -> Vec3 {
    let mut out = hit.emissive;
    if settings.bounce_strength > 0.0 {
        if let Some(source) = bounce_source {
            let albedo = Vec3::new(
                hit.albedo.x.clamp(0.0, 1.0),
                hit.albedo.y.clamp(0.0, 1.0),
                hit.albedo.z.clamp(0.0, 1.0),
            );
            if albedo != Vec3::ZERO {
                let sample_point = hit.point + hit.normal * settings.normal_bias;
                let irradiance = source.sample_irradiance(sample_point, hit.normal);
                out = out
                    + albedo.component_mul(irradiance)
                        * (settings.bounce_strength / std::f32::consts::PI);
            }
        }
    }
    out
}

/// The 8 probes surrounding `point` in `level` with trilinear
/// weights (clamped to the grid). Weights sum to 1.
fn trilinear_corners<'a>(
    settings: &Cascade3Settings,
    level: &'a Cascade3Level,
    point: Vec3,
) -> [(&'a Probe3, f32); 8] {
    let g = (point - settings.bounds_min) * (1.0 / level.spacing);
    let coords = [g.x, g.y, g.z];
    let mut base = [0usize; 3];
    let mut frac = [0.0f32; 3];
    for axis in 0..3 {
        let max = (level.dims[axis] - 1) as f32;
        let clamped = coords[axis].clamp(0.0, max);
        base[axis] = clamped.floor() as usize;
        frac[axis] = clamped - base[axis] as f32;
    }
    let mut corners: [(&Probe3, f32); 8] = [(level.probe(0, 0, 0), 0.0); 8];
    let mut n = 0;
    for dz in 0..2 {
        for dy in 0..2 {
            for dx in 0..2 {
                let x = (base[0] + dx).min(level.dims[0] - 1);
                let y = (base[1] + dy).min(level.dims[1] - 1);
                let z = (base[2] + dz).min(level.dims[2] - 1);
                let w = (if dx == 0 { 1.0 - frac[0] } else { frac[0] })
                    * (if dy == 0 { 1.0 - frac[1] } else { frac[1] })
                    * (if dz == 0 { 1.0 - frac[2] } else { frac[2] });
                corners[n] = (level.probe(x, y, z), w);
                n += 1;
            }
        }
    }
    corners
}

/// Upper level's merged interval continuing ray texel `(i, j)` of
/// resolution `res` at `point`: trilinear over active upper probes
/// (renormalised), each contributing the average of the ray's four
/// exact octahedral children. Background when no active upper probe
/// surrounds the point.
fn sample_level_children(
    settings: &Cascade3Settings,
    upper: &Cascade3Level,
    point: Vec3,
    i: usize,
    j: usize,
    res: usize,
) -> RayInterval {
    let children = octa_children(i, j, res);
    let corners = trilinear_corners(settings, upper, point);
    let mut items: [(RayInterval, f32); 8] = [(RayInterval::EMPTY, 0.0); 8];
    let mut weight_sum = 0.0f32;
    for (n, (probe, w)) in corners.iter().enumerate() {
        if *w > 0.0 && probe.active {
            let child_items: [(RayInterval, f32); 4] =
                children.map(|c| (probe.rays[c], 0.25));
            items[n] = (RayInterval::weighted_average(&child_items), *w);
            weight_sum += w;
        }
    }
    if weight_sum <= 1e-9 {
        return RayInterval::background(settings.background);
    }
    for item in items.iter_mut() {
        item.1 /= weight_sum;
    }
    RayInterval::weighted_average(&items)
}

/// Trilinear-fix merge for one ray: slanted segment traces to each
/// surrounding upper probe's interval start, merged per-neighbour,
/// then trilinearly averaged. See [`MergeMode::TrilinearFix`].
#[allow(clippy::too_many_arguments)]
fn merge_fix(
    scene: &dyn IntervalScene,
    settings: &Cascade3Settings,
    bounce_source: Option<&RadianceCascades3D>,
    upper: &Cascade3Level,
    pos: Vec3,
    dir: Vec3,
    i: usize,
    j: usize,
    res: usize,
    t_min: f32,
    t_max: f32,
) -> RayInterval {
    let children = octa_children(i, j, res);
    let corners = trilinear_corners(settings, upper, pos);
    let start = pos + dir * t_min;
    let mut items: [(RayInterval, f32); 8] = [(RayInterval::EMPTY, 0.0); 8];
    let mut weight_sum = 0.0f32;
    for (n, (probe, w)) in corners.iter().enumerate() {
        if *w <= 0.0 {
            continue;
        }
        weight_sum += w;
        if !probe.active {
            // A buried upper probe cannot continue the ray; treat
            // its share as background rather than renormalising it
            // onto neighbours across the occluder (that renormalise
            // is exactly how plain merging leaks).
            items[n] = (RayInterval::background(settings.background), *w);
            continue;
        }
        // Segment from this ray's interval start to the point where
        // the upper probe's interval begins along the same
        // direction. Tracing the slanted segment (instead of the
        // straight ray plus a sideways jump) keeps the merged path
        // continuous through the band boundary.
        let end = probe.position + dir * t_max;
        let segment = end - start;
        let length = segment.length();
        let own = if length > 1e-9 {
            trace_shaded(
                scene,
                settings,
                bounce_source,
                start,
                segment * (1.0 / length),
                0.0,
                length,
            )
        } else {
            RayInterval::EMPTY
        };
        let child_items: [(RayInterval, f32); 4] = children.map(|c| (probe.rays[c], 0.25));
        let far = RayInterval::weighted_average(&child_items);
        items[n] = (own.merge(far), *w);
    }
    if weight_sum <= 1e-9 {
        return RayInterval::background(settings.background);
    }
    for item in items.iter_mut() {
        item.1 /= weight_sum;
    }
    RayInterval::weighted_average(&items)
}
