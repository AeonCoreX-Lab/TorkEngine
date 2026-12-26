//! 2D radiance cascades: a hierarchy of probe grids where each
//! level doubles the probe spacing, doubles the ray directions and
//! covers the next distance interval. Level `l` traces the interval
//! `[(2^l - 1) * L, (2^(l+1) - 1) * L]` (L = base interval), so the
//! intervals tile `[0, (2^levels - 1) * L]` with no gaps. Levels are
//! merged top-down: a probe ray's radiance is its own interval hit
//! plus, scaled by its transmittance (0 on hit, 1 on miss), the
//! upper cascade sampled bilinearly in space and linearly in angle.
//! Near-field detail comes from dense low levels, far-field from
//! sparse high levels — the classic radiance-cascades trade.
//!
//! Own implementation from the published method (Sannikov,
//! "Radiance Cascades", 2023); no external code is used. Emissive
//! surfaces and a uniform background are the light sources; diffuse
//! bounce off albedo is not modelled yet (see README limits).

use crate::math::{lerp3, Vec2, Vec3};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape2 {
    Circle { center: Vec2, radius: f32 },
    /// Thin wall / emitter segment.
    Segment { a: Vec2, b: Vec2 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CascadeOccluder {
    pub shape: Shape2,
    pub emissive: Vec3,
}

impl CascadeOccluder {
    pub fn circle(center: Vec2, radius: f32, emissive: Vec3) -> Self {
        Self {
            shape: Shape2::Circle {
                center,
                radius: radius.max(0.0),
            },
            emissive,
        }
    }
    pub fn segment(a: Vec2, b: Vec2, emissive: Vec3) -> Self {
        Self {
            shape: Shape2::Segment { a, b },
            emissive,
        }
    }

    /// Smallest positive ray parameter hitting this shape, if any.
    fn ray_hit(&self, origin: Vec2, dir: Vec2) -> Option<f32> {
        const EPS: f32 = 1e-6;
        match self.shape {
            Shape2::Circle { center, radius } => {
                let oc = origin - center;
                // |oc + t dir|^2 = r^2, dir normalised.
                let b = oc.dot(dir);
                let c = oc.dot(oc) - radius * radius;
                let disc = b * b - c;
                if disc < 0.0 {
                    return None;
                }
                let s = disc.sqrt();
                let t0 = -b - s;
                if t0 > EPS {
                    return Some(t0);
                }
                let t1 = -b + s;
                if t1 > EPS {
                    return Some(t1);
                }
                None
            }
            Shape2::Segment { a, b } => {
                let edge = b - a;
                let denom = dir.x * edge.y - dir.y * edge.x;
                if denom.abs() < EPS {
                    return None;
                }
                let ao = a - origin;
                let t = (ao.x * edge.y - ao.y * edge.x) / denom;
                let u = (ao.x * dir.y - ao.y * dir.x) / denom;
                if t > EPS && (0.0..=1.0).contains(&u) {
                    Some(t)
                } else {
                    None
                }
            }
        }
    }
}

/// The 2D scene cascades are baked against.
#[derive(Clone, Debug, Default)]
pub struct Scene2D {
    pub occluders: Vec<CascadeOccluder>,
}

impl Scene2D {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn add(&mut self, occluder: CascadeOccluder) {
        self.occluders.push(occluder);
    }

    /// Nearest hit with `t` in `(t_min, t_max]`: (distance, emissive).
    pub fn trace_interval(
        &self,
        origin: Vec2,
        dir: Vec2,
        t_min: f32,
        t_max: f32,
    ) -> Option<(f32, Vec3)> {
        let dir = dir.normalized();
        let mut best: Option<(f32, Vec3)> = None;
        for occ in &self.occluders {
            if let Some(t) = occ.ray_hit(origin, dir) {
                if t > t_min && t <= t_max && best.map_or(true, |(bt, _)| t < bt) {
                    best = Some((t, occ.emissive));
                }
            }
        }
        best
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CascadeSettings {
    pub bounds_min: Vec2,
    pub bounds_max: Vec2,
    pub levels: usize,
    /// Probe spacing of level 0 (doubles per level).
    pub base_spacing: f32,
    /// Ray directions of level 0 (doubles per level).
    pub base_directions: usize,
    /// Interval length of level 0 (doubles per level).
    pub base_interval: f32,
    /// Radiance arriving from beyond the farthest interval.
    pub background: Vec3,
}

impl Default for CascadeSettings {
    fn default() -> Self {
        Self {
            bounds_min: Vec2::ZERO,
            bounds_max: Vec2::new(8.0, 8.0),
            levels: 4,
            base_spacing: 0.5,
            base_directions: 8,
            base_interval: 0.5,
            background: Vec3::ZERO,
        }
    }
}

/// One merged probe ray: radiance already includes every upper
/// cascade (and the background) behind its interval.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ProbeRay {
    pub radiance: Vec3,
    /// 1 when the ray's own interval was empty, 0 when it hit.
    pub transmittance: f32,
}

#[derive(Clone, Debug)]
pub struct CascadeLevel {
    pub spacing: f32,
    pub directions: usize,
    pub interval: (f32, f32),
    pub dims: [usize; 2],
    /// Row-major probes, each with `directions` rays.
    pub probes: Vec<Vec<ProbeRay>>,
}

impl CascadeLevel {
    pub fn probe_count(&self) -> usize {
        self.dims[0] * self.dims[1]
    }
    pub fn ray_count(&self) -> usize {
        self.probe_count() * self.directions
    }
}

/// Direction of ray `i` out of `count`, evenly spread over the circle.
pub fn ray_direction(i: usize, count: usize) -> Vec2 {
    let angle = (i as f32 + 0.5) / count as f32 * std::f32::consts::TAU;
    Vec2::new(angle.cos(), angle.sin())
}

#[derive(Clone, Debug)]
pub struct RadianceCascades {
    settings: CascadeSettings,
    levels: Vec<CascadeLevel>,
}

impl RadianceCascades {
    /// Bake all cascade levels against `scene`, merging top-down.
    pub fn build(scene: &Scene2D, settings: CascadeSettings) -> Self {
        let levels_n = settings.levels.max(1);
        let size = settings.bounds_max - settings.bounds_min;
        let mut levels: Vec<CascadeLevel> = Vec::with_capacity(levels_n);

        // Build level shells first (geometry only), fill top-down.
        for l in 0..levels_n {
            let scale = (1usize << l) as f32;
            let spacing = settings.base_spacing * scale;
            let directions = settings.base_directions.max(1) << l;
            let interval = (
                (scale - 1.0) * settings.base_interval,
                (2.0 * scale - 1.0) * settings.base_interval,
            );
            let dims = [
                ((size.x / spacing).floor() as usize + 1).max(1),
                ((size.y / spacing).floor() as usize + 1).max(1),
            ];
            levels.push(CascadeLevel {
                spacing,
                directions,
                interval,
                dims,
                probes: vec![vec![ProbeRay::default(); directions]; dims[0] * dims[1]],
            });
        }

        for l in (0..levels_n).rev() {
            for py in 0..levels[l].dims[1] {
                for px in 0..levels[l].dims[0] {
                    let pos = probe_position(&settings, &levels[l], px, py);
                    for d in 0..levels[l].directions {
                        let dir = ray_direction(d, levels[l].directions);
                        let (t_min, t_max) = levels[l].interval;
                        let (own, transmittance) =
                            match scene.trace_interval(pos, dir, t_min, t_max) {
                                Some((_, emissive)) => (emissive, 0.0),
                                None => (Vec3::ZERO, 1.0),
                            };
                        // Interval merging: whatever lies beyond this
                        // interval (upper cascade or background) shows
                        // through only if this interval was empty.
                        let beyond = if l + 1 < levels_n {
                            sample_level(&settings, &levels[l + 1], pos, dir)
                        } else {
                            settings.background
                        };
                        let idx = py * levels[l].dims[0] + px;
                        levels[l].probes[idx][d] = ProbeRay {
                            radiance: own + beyond * transmittance,
                            transmittance,
                        };
                    }
                }
            }
        }

        Self { settings, levels }
    }

    pub fn settings(&self) -> CascadeSettings {
        self.settings
    }
    pub fn levels(&self) -> &[CascadeLevel] {
        &self.levels
    }
    pub fn total_rays(&self) -> usize {
        self.levels.iter().map(|l| l.ray_count()).sum()
    }
    /// Farthest distance any cascade interval reaches.
    pub fn max_reach(&self) -> f32 {
        self.levels.last().map_or(0.0, |l| l.interval.1)
    }

    /// Merged radiance arriving at `point` from direction `dir`
    /// (level 0, bilinear in space, linear in angle).
    pub fn sample_radiance(&self, point: Vec2, dir: Vec2) -> Vec3 {
        sample_level(&self.settings, &self.levels[0], point, dir.normalized())
    }

    /// Irradiance estimate at `point`: mean merged radiance over all
    /// level-0 directions, bilinearly interpolated between probes.
    /// (Mean radiance; multiply by pi for a Lambertian irradiance
    /// convention if your renderer wants one.)
    pub fn sample_irradiance(&self, point: Vec2) -> Vec3 {
        let level = &self.levels[0];
        let mut sum = Vec3::ZERO;
        for d in 0..level.directions {
            sum = sum + sample_level(
                &self.settings,
                level,
                point,
                ray_direction(d, level.directions),
            );
        }
        sum * (1.0 / level.directions as f32)
    }
}

fn probe_position(settings: &CascadeSettings, level: &CascadeLevel, px: usize, py: usize) -> Vec2 {
    settings.bounds_min + Vec2::new(px as f32, py as f32) * level.spacing
}

/// Bilinear (space) + linear (angle) sample of one cascade level.
fn sample_level(settings: &CascadeSettings, level: &CascadeLevel, point: Vec2, dir: Vec2) -> Vec3 {
    // Spatial bilinear weights, clamped to the probe grid.
    let g = (point - settings.bounds_min) * (1.0 / level.spacing);
    let max_x = (level.dims[0] - 1) as f32;
    let max_y = (level.dims[1] - 1) as f32;
    let gx = g.x.clamp(0.0, max_x);
    let gy = g.y.clamp(0.0, max_y);
    let x0 = gx.floor() as usize;
    let y0 = gy.floor() as usize;
    let x1 = (x0 + 1).min(level.dims[0] - 1);
    let y1 = (y0 + 1).min(level.dims[1] - 1);
    let fx = gx - x0 as f32;
    let fy = gy - y0 as f32;

    // Angular interpolation between the two nearest stored directions.
    let angle = dir.y.atan2(dir.x);
    let mut a = angle / std::f32::consts::TAU;
    if a < 0.0 {
        a += 1.0;
    }
    // Stored ray i sits at (i + 0.5) / directions of the circle.
    let pos = a * level.directions as f32 - 0.5;
    let i0 = pos.floor();
    let fa = pos - i0;
    let d0 = (i0 as i64).rem_euclid(level.directions as i64) as usize;
    let d1 = (d0 + 1) % level.directions;

    let at = |px: usize, py: usize| -> Vec3 {
        let probe = &level.probes[py * level.dims[0] + px];
        lerp3(probe[d0].radiance, probe[d1].radiance, fa)
    };
    let top = lerp3(at(x0, y0), at(x1, y0), fx);
    let bottom = lerp3(at(x0, y1), at(x1, y1), fx);
    lerp3(top, bottom, fy)
}
