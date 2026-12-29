//! Hillaire-style atmosphere LUTs — CPU reference.
//!
//! Design source (ideas only, own implementation):
//! S. Hillaire, "A Scalable and Production Ready Sky and
//! Atmosphere Rendering Technique", Eurographics Symposium on
//! Rendering 2020 (CGF 39(4), doi:10.1111/cgf.14050). The paper
//! replaces Bruneton & Neyret's high-dimensional precomputed
//! table (EGSR 2008) with small LUTs recomputed when parameters
//! or sun change: a transmittance LUT, a multiple-scattering
//! LUT, a camera-relative sky-view LUT, and an aerial-
//! perspective froxel volume. Bruneton's reference repo is
//! inactive (see `docs/roadmap.md` audit), so TorkEngine takes
//! the Hillaire decomposition, implemented here from the
//! paper's description — no upstream code copied.
//!
//! This module is the ground truth the compute shader
//! `gpu/shaders/atmosphere_sky.glsl` mirrors (harness-dispatched
//! in `gpu/tork_gpu_harness.gd`, lavapipe readback-asserted
//! against the fixture values in `tests/atmosphere_gpu_parity.rs`).
//! All LUTs use texel-centre mapping on both sides, and the
//! shader bilinearly samples transmittance/multi-scatter with
//! the same weights as `sample` here. It is a CPU
//! reference: LUT builds are milliseconds-to-tens-of-ms work
//! for a parameter/sun change, not per-pixel work. The sky
//! pass itself is two texture fetches (sky-view + sun-disc
//! transmittance), which is what makes the technique viable
//! on budget phones; the heavy tier (per-frame LUT rebuild at
//! full Hillaire sizes) is compile-time optional in the
//! engine build and off in the budget phone profile.
//!
//! Units: kilometres, radiance in arbitrary HDR units scaled
//! by `sun_intensity` (tone mapping is the renderer's job).
//! Default parameters are Hillaire's Earth values.
//!
//! Honest limits: single scattering is ray-marched exactly
//! against the density profile; multiple scattering uses the
//! paper's geometric-series idea with a directional integral
//! estimate, not a path-traced ground truth. No clouds, no
//! volumetric shadows, no ozone variation with season, ground
//! is a flat-albedo sphere. Night sky is physical darkness
//! (no moon/stars — those are scene content, not atmosphere).

/// Atmosphere parameters. Lengths in km, coefficients per km.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AtmosphereParams {
    pub ground_radius_km: f32,
    pub top_radius_km: f32,
    /// Rayleigh scattering coefficient at sea level (RGB).
    pub rayleigh_scattering: [f32; 3],
    pub rayleigh_scale_height_km: f32,
    pub mie_scattering: f32,
    pub mie_extinction: f32,
    pub mie_scale_height_km: f32,
    /// Henyey-Greenstein asymmetry, in (-1, 1).
    pub mie_g: f32,
    /// Ozone absorption coefficient at the tent peak (RGB).
    pub ozone_absorption: [f32; 3],
    pub ozone_center_km: f32,
    pub ozone_half_width_km: f32,
    pub sun_intensity: f32,
    pub ground_albedo: [f32; 3],
}

impl Default for AtmosphereParams {
    /// Earth values from Hillaire 2020, Table 1 (converted
    /// from per-metre to per-kilometre).
    fn default() -> Self {
        Self {
            ground_radius_km: 6360.0,
            top_radius_km: 6460.0,
            rayleigh_scattering: [0.005802, 0.013558, 0.033100],
            rayleigh_scale_height_km: 8.0,
            mie_scattering: 0.003996,
            mie_extinction: 0.004440,
            mie_scale_height_km: 1.2,
            mie_g: 0.8,
            ozone_absorption: [0.000650, 0.001881, 0.000085],
            ozone_center_km: 25.0,
            ozone_half_width_km: 15.0,
            sun_intensity: 10.0,
            ground_albedo: [0.3, 0.3, 0.3],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AtmosphereError {
    NonFinite,
    BadRadii,
    BadScaleHeight,
    BadMieG,
    NegativeCoefficient,
    BadLutSize,
    BadSteps,
}

impl AtmosphereParams {
    pub fn validate(&self) -> Result<(), AtmosphereError> {
        let scalars = [
            self.ground_radius_km,
            self.top_radius_km,
            self.rayleigh_scale_height_km,
            self.mie_scattering,
            self.mie_extinction,
            self.mie_scale_height_km,
            self.mie_g,
            self.ozone_center_km,
            self.ozone_half_width_km,
            self.sun_intensity,
        ];
        if scalars.iter().any(|v| !v.is_finite())
            || self.rayleigh_scattering.iter().any(|v| !v.is_finite())
            || self.ozone_absorption.iter().any(|v| !v.is_finite())
            || self.ground_albedo.iter().any(|v| !v.is_finite())
        {
            return Err(AtmosphereError::NonFinite);
        }
        if self.ground_radius_km <= 0.0 || self.top_radius_km <= self.ground_radius_km {
            return Err(AtmosphereError::BadRadii);
        }
        if self.rayleigh_scale_height_km <= 0.0
            || self.mie_scale_height_km <= 0.0
            || self.ozone_half_width_km <= 0.0
        {
            return Err(AtmosphereError::BadScaleHeight);
        }
        if !(-1.0 < self.mie_g && self.mie_g < 1.0) {
            return Err(AtmosphereError::BadMieG);
        }
        if self.mie_scattering < 0.0
            || self.mie_extinction < self.mie_scattering
            || self.sun_intensity < 0.0
            || self.rayleigh_scattering.iter().any(|v| *v < 0.0)
            || self.ozone_absorption.iter().any(|v| *v < 0.0)
            || self.ground_albedo.iter().any(|v| !(0.0..=1.0).contains(v))
        {
            return Err(AtmosphereError::NegativeCoefficient);
        }
        Ok(())
    }

    pub fn atmosphere_height_km(&self) -> f32 {
        self.top_radius_km - self.ground_radius_km
    }

    /// Density factors (rayleigh, mie, ozone) at altitude.
    pub fn density(&self, altitude_km: f32) -> (f32, f32, f32) {
        let h = altitude_km.max(0.0);
        let rayleigh = (-h / self.rayleigh_scale_height_km).exp();
        let mie = (-h / self.mie_scale_height_km).exp();
        let ozone =
            (1.0 - (h - self.ozone_center_km).abs() / self.ozone_half_width_km).clamp(0.0, 1.0);
        (rayleigh, mie, ozone)
    }

    /// Extinction coefficient (RGB, per km) at altitude.
    pub fn extinction(&self, altitude_km: f32) -> [f32; 3] {
        let (r, m, o) = self.density(altitude_km);
        [
            self.rayleigh_scattering[0] * r
                + self.mie_extinction * m
                + self.ozone_absorption[0] * o,
            self.rayleigh_scattering[1] * r
                + self.mie_extinction * m
                + self.ozone_absorption[1] * o,
            self.rayleigh_scattering[2] * r
                + self.mie_extinction * m
                + self.ozone_absorption[2] * o,
        ]
    }

    /// Scattering coefficient (RGB, per km) at altitude.
    pub fn scattering(&self, altitude_km: f32) -> [f32; 3] {
        let (r, m, _) = self.density(altitude_km);
        [
            self.rayleigh_scattering[0] * r + self.mie_scattering * m,
            self.rayleigh_scattering[1] * r + self.mie_scattering * m,
            self.rayleigh_scattering[2] * r + self.mie_scattering * m,
        ]
    }
}

/// Rayleigh phase function, cos_theta = dot(view, sun).
pub fn rayleigh_phase(cos_theta: f32) -> f32 {
    3.0 / (16.0 * std::f32::consts::PI) * (1.0 + cos_theta * cos_theta)
}

/// Henyey-Greenstein phase function.
pub fn mie_phase(cos_theta: f32, g: f32) -> f32 {
    let g2 = g * g;
    let denom = (1.0 + g2 - 2.0 * g * cos_theta).max(1e-6);
    (1.0 - g2) / (4.0 * std::f32::consts::PI * denom * denom.sqrt())
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn len(a: [f32; 3]) -> f32 {
    dot(a, a).sqrt()
}
fn normalize(a: [f32; 3]) -> [f32; 3] {
    let l = len(a).max(1e-9);
    [a[0] / l, a[1] / l, a[2] / l]
}

/// Ray/sphere intersections (t_near, t_far), if any.
fn ray_sphere(origin: [f32; 3], dir: [f32; 3], radius: f32) -> Option<(f32, f32)> {
    let b = dot(origin, dir);
    let c = dot(origin, origin) - radius * radius;
    let disc = b * b - c;
    if disc < 0.0 {
        return None;
    }
    let s = disc.sqrt();
    Some((-b - s, -b + s))
}

/// Transmittance from `origin` (planet-centred, km) toward
/// `dir` out to the top of the atmosphere. Zero if the ray
/// hits the ground first. Ray-marched optical depth.
pub fn transmittance_to_space(
    params: &AtmosphereParams,
    origin: [f32; 3],
    dir: [f32; 3],
    steps: usize,
) -> [f32; 3] {
    let dir = normalize(dir);
    if let Some((t0, _)) = ray_sphere(origin, dir, params.ground_radius_km) {
        if t0 > 0.0 {
            return [0.0; 3];
        }
    }
    let t_max = match ray_sphere(origin, dir, params.top_radius_km) {
        Some((_, t1)) if t1 > 0.0 => t1,
        _ => return [1.0; 3],
    };
    let dt = t_max / steps.max(1) as f32;
    let mut optical = [0.0f32; 3];
    for i in 0..steps.max(1) {
        let t = (i as f32 + 0.5) * dt;
        let p = [
            origin[0] + dir[0] * t,
            origin[1] + dir[1] * t,
            origin[2] + dir[2] * t,
        ];
        let alt = len(p) - params.ground_radius_km;
        let ext = params.extinction(alt);
        for ch in 0..3 {
            optical[ch] += ext[ch] * dt;
        }
    }
    [
        (-optical[0]).exp(),
        (-optical[1]).exp(),
        (-optical[2]).exp(),
    ]
}

/// Transmittance LUT: x = view-zenith cosine mapped from
/// [-1, 1], y = altitude fraction. Hillaire's shipped size is
/// 256x64; budget profile may use 128x32.
#[derive(Clone, Debug)]
pub struct TransmittanceLut {
    pub width: usize,
    pub height: usize,
    pub data: Vec<[f32; 3]>,
}

impl TransmittanceLut {
    pub fn build(
        params: &AtmosphereParams,
        width: usize,
        height: usize,
        steps: usize,
    ) -> Result<Self, AtmosphereError> {
        params.validate()?;
        if width < 2 || height < 2 || width > 1024 || height > 1024 {
            return Err(AtmosphereError::BadLutSize);
        }
        if steps == 0 || steps > 4096 {
            return Err(AtmosphereError::BadSteps);
        }
        let mut data = Vec::with_capacity(width * height);
        for y in 0..height {
            // Texel-centre mapping, identical to the shader's
            // (pos + 0.5) / size uv.
            let alt = (y as f32 + 0.5) / height as f32 * params.atmosphere_height_km();
            let origin = [0.0, params.ground_radius_km + alt, 0.0];
            for x in 0..width {
                let mu = (x as f32 + 0.5) / width as f32 * 2.0 - 1.0;
                let dir = [(1.0 - mu * mu).max(0.0).sqrt(), mu, 0.0];
                data.push(transmittance_to_space(params, origin, dir, steps));
            }
        }
        Ok(Self {
            width,
            height,
            data,
        })
    }

    /// Bilinear sample by altitude (km) and zenith cosine.
    pub fn sample(&self, params: &AtmosphereParams, altitude_km: f32, mu: f32) -> [f32; 3] {
        let (u, v) = lut_sample_coords(
            self.width,
            self.height,
            altitude_km / params.atmosphere_height_km(),
            mu,
        );
        bilinear(&self.data, self.width, self.height, u, v)
    }
}

/// Texel-space bilinear coordinates for a LUT whose texel
/// centres map x: mu in [-1, 1], y: altitude fraction in
/// [0, 1]. The shader's manual bilinear fetch uses the same
/// formula (`lut_uv_to_texel` in atmosphere_sky.glsl).
pub fn lut_sample_coords(width: usize, height: usize, alt_fraction: f32, mu: f32) -> (f32, f32) {
    let u = ((mu.clamp(-1.0, 1.0) + 1.0) * 0.5 * width as f32 - 0.5).clamp(0.0, (width - 1) as f32);
    let v = (alt_fraction.clamp(0.0, 1.0) * height as f32 - 0.5).clamp(0.0, (height - 1) as f32);
    (u, v)
}

fn bilinear(data: &[[f32; 3]], w: usize, h: usize, u: f32, v: f32) -> [f32; 3] {
    let x0 = (u.floor() as usize).min(w - 1);
    let y0 = (v.floor() as usize).min(h - 1);
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let fx = u - x0 as f32;
    let fy = v - y0 as f32;
    let mut out = [0.0; 3];
    for ch in 0..3 {
        let a = data[y0 * w + x0][ch] * (1.0 - fx) + data[y0 * w + x1][ch] * fx;
        let b = data[y1 * w + x0][ch] * (1.0 - fx) + data[y1 * w + x1][ch] * fx;
        out[ch] = a * (1.0 - fy) + b * fy;
    }
    out
}

/// Multiple-scattering LUT: x = sun-zenith cosine, y =
/// altitude fraction. Stores the infinite-bounce radiance
/// factor Psi (Hillaire 2020 §5.4): the second-order
/// contribution estimated by a directional integral, summed
/// as a geometric series `L2 / (1 - f_ms)`.
#[derive(Clone, Debug)]
pub struct MultiScatterLut {
    pub width: usize,
    pub height: usize,
    pub data: Vec<[f32; 3]>,
}

impl MultiScatterLut {
    pub fn build(
        params: &AtmosphereParams,
        transmittance: &TransmittanceLut,
        width: usize,
        height: usize,
    ) -> Result<Self, AtmosphereError> {
        params.validate()?;
        if width < 2 || height < 2 || width > 256 || height > 256 {
            return Err(AtmosphereError::BadLutSize);
        }
        // Fibonacci sphere directions for the directional integral.
        let n_dir = 64usize;
        let golden = std::f32::consts::PI * (3.0 - 5.0f32.sqrt());
        let dirs: Vec<[f32; 3]> = (0..n_dir)
            .map(|i| {
                let y = 1.0 - (i as f32 + 0.5) / n_dir as f32 * 2.0;
                let r = (1.0 - y * y).max(0.0).sqrt();
                let theta = golden * i as f32;
                [r * theta.cos(), y, r * theta.sin()]
            })
            .collect();

        let mut data = Vec::with_capacity(width * height);
        for y in 0..height {
            let alt = (y as f32 + 0.5) / height as f32 * params.atmosphere_height_km();
            let origin = [0.0, params.ground_radius_km + alt, 0.0];
            for x in 0..width {
                let mu_sun = (x as f32 + 0.5) / width as f32 * 2.0 - 1.0;
                let sun_dir = [(1.0 - mu_sun * mu_sun).max(0.0).sqrt(), mu_sun, 0.0];
                // Average single-scattered radiance over directions
                // (the L2 estimate) and the mean scattering
                // fraction f_ms for the geometric series.
                let mut l2 = [0.0f32; 3];
                let mut f_ms = [0.0f32; 3];
                for dir in &dirs {
                    let march = march_scattering(
                        params,
                        Some(transmittance),
                        None,
                        origin,
                        *dir,
                        sun_dir,
                        f32::INFINITY,
                        12,
                    );
                    for ch in 0..3 {
                        l2[ch] += march.radiance[ch] / n_dir as f32;
                        // Fraction of light scattered (not absorbed)
                        // along this path, bounded below 1.
                        f_ms[ch] += (1.0 - march.transmittance[ch]) * 0.9 / n_dir as f32;
                    }
                }
                let mut psi = [0.0; 3];
                for ch in 0..3 {
                    psi[ch] = l2[ch] / (1.0 - f_ms[ch].clamp(0.0, 0.95));
                }
                data.push(psi);
            }
        }
        Ok(Self {
            width,
            height,
            data,
        })
    }

    pub fn sample(&self, params: &AtmosphereParams, altitude_km: f32, mu_sun: f32) -> [f32; 3] {
        let (u, v) = lut_sample_coords(
            self.width,
            self.height,
            altitude_km / params.atmosphere_height_km(),
            mu_sun,
        );
        bilinear(&self.data, self.width, self.height, u, v)
    }
}

pub struct MarchResult {
    pub radiance: [f32; 3],
    pub transmittance: [f32; 3],
    pub hit_ground: bool,
}

/// Ray-march single scattering (+ multiple-scattering term if
/// a LUT is given) from `origin` along `dir` for at most
/// `max_distance_km`. Sun visibility per step comes from the
/// transmittance LUT when supplied, else a direct march.
#[allow(clippy::too_many_arguments)]
pub fn march_scattering(
    params: &AtmosphereParams,
    transmittance: Option<&TransmittanceLut>,
    multi_scatter: Option<&MultiScatterLut>,
    origin: [f32; 3],
    dir: [f32; 3],
    sun_dir: [f32; 3],
    max_distance_km: f32,
    steps: usize,
) -> MarchResult {
    let dir = normalize(dir);
    let sun_dir = normalize(sun_dir);
    let mut t_max = max_distance_km;
    let mut hit_ground = false;
    if let Some((t0, _)) = ray_sphere(origin, dir, params.ground_radius_km) {
        if t0 > 0.0 && t0 < t_max {
            t_max = t0;
            hit_ground = true;
        }
    }
    if let Some((_, t1)) = ray_sphere(origin, dir, params.top_radius_km) {
        if t1 > 0.0 && t1 < t_max {
            t_max = t1;
        }
    }
    if !t_max.is_finite() || t_max <= 0.0 {
        return MarchResult {
            radiance: [0.0; 3],
            transmittance: [1.0; 3],
            hit_ground,
        };
    }
    let steps = steps.clamp(1, 4096);
    let dt = t_max / steps as f32;
    let cos_theta = dot(dir, sun_dir).clamp(-1.0, 1.0);
    let phase_r = rayleigh_phase(cos_theta);
    let phase_m = mie_phase(cos_theta, params.mie_g);
    let mut radiance = [0.0f32; 3];
    let mut throughput = [1.0f32; 3];
    for i in 0..steps {
        let t = (i as f32 + 0.5) * dt;
        let p = [
            origin[0] + dir[0] * t,
            origin[1] + dir[1] * t,
            origin[2] + dir[2] * t,
        ];
        let r = len(p);
        let alt = r - params.ground_radius_km;
        let up = [p[0] / r, p[1] / r, p[2] / r];
        let mu_sun = dot(up, sun_dir);
        let sun_t = match transmittance {
            Some(lut) => lut.sample(params, alt, mu_sun),
            None => transmittance_to_space(params, p, sun_dir, 16),
        };
        let (dens_r, dens_m, _) = params.density(alt);
        let ext = params.extinction(alt);
        // Segment transmittance (midpoint rule).
        let seg_t = [
            (-ext[0] * dt).exp(),
            (-ext[1] * dt).exp(),
            (-ext[2] * dt).exp(),
        ];
        let ms = multi_scatter.map(|lut| lut.sample(params, alt, mu_sun));
        for ch in 0..3 {
            let scat_r = params.rayleigh_scattering[ch] * dens_r;
            let scat_m = params.mie_scattering * dens_m;
            let single = (scat_r * phase_r + scat_m * phase_m) * sun_t[ch] * params.sun_intensity;
            let multi = ms.map(|m| (scat_r + scat_m) * m[ch]).unwrap_or(0.0);
            // Analytic segment integral factor (1 - T_seg)/ext
            // avoids step-size bias near the ground.
            let integral = if ext[ch] > 1e-9 {
                (1.0 - seg_t[ch]) / ext[ch]
            } else {
                dt
            };
            radiance[ch] += throughput[ch] * (single + multi) * integral;
            throughput[ch] *= seg_t[ch];
        }
    }
    if hit_ground {
        // Lambertian ground lit by the sun through the
        // atmosphere (earthshine term for downward rays).
        let p = [
            origin[0] + dir[0] * t_max,
            origin[1] + dir[1] * t_max,
            origin[2] + dir[2] * t_max,
        ];
        let r = len(p).max(1e-9);
        let up = [p[0] / r, p[1] / r, p[2] / r];
        let n_dot_l = dot(up, sun_dir).max(0.0);
        let sun_t = match transmittance {
            Some(lut) => lut.sample(params, 0.0, dot(up, sun_dir)),
            None => transmittance_to_space(params, p, sun_dir, 16),
        };
        for ch in 0..3 {
            radiance[ch] += throughput[ch]
                * params.ground_albedo[ch]
                * n_dot_l
                * sun_t[ch]
                * params.sun_intensity
                / std::f32::consts::PI;
        }
    }
    MarchResult {
        radiance,
        transmittance: throughput,
        hit_ground,
    }
}

/// Sky-view LUT: camera-relative panorama. u = azimuth,
/// v = non-linear latitude (Hillaire's mapping packs texels
/// at the horizon): v = 0.5 + 0.5*sign(l)*sqrt(|l|/(pi/2)).
/// Sun disc is NOT in this LUT (too low resolution); it is
/// composited separately with a transmittance fetch, exactly
/// as in the paper.
#[derive(Clone, Debug)]
pub struct SkyViewLut {
    pub width: usize,
    pub height: usize,
    pub camera_altitude_km: f32,
    pub sun_dir: [f32; 3],
    pub data: Vec<[f32; 3]>,
}

pub fn sky_view_dir(u: f32, v: f32) -> [f32; 3] {
    let azimuth = u * 2.0 * std::f32::consts::PI;
    let s = v * 2.0 - 1.0;
    let latitude = s.signum() * s * s * std::f32::consts::FRAC_PI_2;
    let (sin_lat, cos_lat) = latitude.sin_cos();
    [cos_lat * azimuth.sin(), sin_lat, cos_lat * azimuth.cos()]
}

pub fn sky_view_uv(dir: [f32; 3]) -> (f32, f32) {
    let dir = normalize(dir);
    let latitude = dir[1].clamp(-1.0, 1.0).asin();
    let s = latitude.signum() * (latitude.abs() / std::f32::consts::FRAC_PI_2).sqrt();
    let v = 0.5 + 0.5 * s;
    let mut azimuth = dir[0].atan2(dir[2]);
    if azimuth < 0.0 {
        azimuth += 2.0 * std::f32::consts::PI;
    }
    (azimuth / (2.0 * std::f32::consts::PI), v)
}

impl SkyViewLut {
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        params: &AtmosphereParams,
        transmittance: &TransmittanceLut,
        multi_scatter: &MultiScatterLut,
        width: usize,
        height: usize,
        camera_altitude_km: f32,
        sun_dir: [f32; 3],
        steps: usize,
    ) -> Result<Self, AtmosphereError> {
        params.validate()?;
        if width < 4 || height < 4 || width > 1024 || height > 1024 {
            return Err(AtmosphereError::BadLutSize);
        }
        if steps == 0 || steps > 4096 {
            return Err(AtmosphereError::BadSteps);
        }
        let origin = [
            0.0,
            params.ground_radius_km + camera_altitude_km.max(0.0),
            0.0,
        ];
        let mut data = Vec::with_capacity(width * height);
        for y in 0..height {
            let v = (y as f32 + 0.5) / height as f32;
            for x in 0..width {
                let u = (x as f32 + 0.5) / width as f32;
                let dir = sky_view_dir(u, v);
                let march = march_scattering(
                    params,
                    Some(transmittance),
                    Some(multi_scatter),
                    origin,
                    dir,
                    sun_dir,
                    f32::INFINITY,
                    steps,
                );
                data.push(march.radiance);
            }
        }
        Ok(Self {
            width,
            height,
            camera_altitude_km,
            sun_dir: normalize(sun_dir),
            data,
        })
    }

    /// Sample distant-sky radiance for a world view direction
    /// (y-up, camera at the LUT's altitude). Azimuth wraps.
    pub fn sample(&self, dir: [f32; 3]) -> [f32; 3] {
        let (u, v) = sky_view_uv(dir);
        let x = (u * self.width as f32 - 0.5).rem_euclid(self.width as f32);
        let y = (v * self.height as f32 - 0.5).clamp(0.0, (self.height - 1) as f32);
        // Wrap-aware bilinear in u.
        let x0 = x.floor() as usize % self.width;
        let x1 = (x0 + 1) % self.width;
        let y0 = (y.floor() as usize).min(self.height - 1);
        let y1 = (y0 + 1).min(self.height - 1);
        let fx = x - x.floor();
        let fy = y - y0 as f32;
        let mut out = [0.0; 3];
        for ch in 0..3 {
            let a = self.data[y0 * self.width + x0][ch] * (1.0 - fx)
                + self.data[y0 * self.width + x1][ch] * fx;
            let b = self.data[y1 * self.width + x0][ch] * (1.0 - fx)
                + self.data[y1 * self.width + x1][ch] * fx;
            out[ch] = a * (1.0 - fy) + b * fy;
        }
        out
    }
}

/// Sun-disc radiance for a view direction: disc mask times
/// sun intensity times atmospheric transmittance toward the
/// sun. Composited over the sky-view LUT sample.
pub fn sun_disc_radiance(
    params: &AtmosphereParams,
    transmittance: &TransmittanceLut,
    camera_altitude_km: f32,
    view_dir: [f32; 3],
    sun_dir: [f32; 3],
    sun_angular_radius_rad: f32,
) -> [f32; 3] {
    let view_dir = normalize(view_dir);
    let sun_dir = normalize(sun_dir);
    let cos_angle = dot(view_dir, sun_dir).clamp(-1.0, 1.0);
    if cos_angle < sun_angular_radius_rad.cos() {
        return [0.0; 3];
    }
    let t = transmittance.sample(params, camera_altitude_km, sun_dir[1]);
    [
        t[0] * params.sun_intensity,
        t[1] * params.sun_intensity,
        t[2] * params.sun_intensity,
    ]
}

/// Aerial perspective for one fragment: in-scattered radiance
/// and transmittance between camera and fragment, applied as
/// `colour * transmittance + inscatter`. This is the value a
/// froxel of the aerial-perspective volume stores.
#[allow(clippy::too_many_arguments)]
pub fn aerial_perspective(
    params: &AtmosphereParams,
    transmittance: &TransmittanceLut,
    multi_scatter: &MultiScatterLut,
    camera_altitude_km: f32,
    view_dir: [f32; 3],
    sun_dir: [f32; 3],
    distance_km: f32,
    steps: usize,
) -> ([f32; 3], [f32; 3]) {
    let origin = [
        0.0,
        params.ground_radius_km + camera_altitude_km.max(0.0),
        0.0,
    ];
    let march = march_scattering(
        params,
        Some(transmittance),
        Some(multi_scatter),
        origin,
        view_dir,
        sun_dir,
        distance_km.max(0.0),
        steps,
    );
    (march.radiance, march.transmittance)
}

/// Day-night helper: sun direction from elevation/azimuth in
/// radians (y-up world). Elevation below the horizon gives a
/// physically dark sky from the LUTs — no special-casing.
pub fn sun_dir_from_elevation_azimuth(elevation_rad: f32, azimuth_rad: f32) -> [f32; 3] {
    let (sin_e, cos_e) = elevation_rad.sin_cos();
    [cos_e * azimuth_rad.sin(), sin_e, cos_e * azimuth_rad.cos()]
}

/// Quality tiers. Budget phone: smaller LUTs, rebuild only on
/// sun/parameter change. Full: Hillaire's shipped sizes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AtmosphereQuality {
    Budget,
    Full,
}

impl AtmosphereQuality {
    pub fn lut_sizes(&self) -> (usize, usize, usize, usize, usize, usize) {
        // (transmittance w/h, multi w/h, sky-view w/h)
        match self {
            AtmosphereQuality::Budget => (128, 32, 16, 16, 96, 48),
            AtmosphereQuality::Full => (256, 64, 32, 32, 200, 100),
        }
    }
    pub fn march_steps(&self) -> usize {
        match self {
            AtmosphereQuality::Budget => 16,
            AtmosphereQuality::Full => 32,
        }
    }
}
