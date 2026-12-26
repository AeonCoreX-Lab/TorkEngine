//! Atmospheric scattering parameters and horizon geometry.
//!
//! Coefficients are the standard Earth-like sea-level values used
//! by real-time scattering models (Rayleigh beta per RGB channel,
//! Mie beta, exponential scale heights). They are rendering
//! parameters, not a weather simulation: no humidity, no aerosol
//! variation, no refraction.

#[derive(Clone, Copy, Debug)]
pub struct AtmosphereParams {
    /// Rayleigh scattering coefficient at sea level, per metre, RGB.
    pub rayleigh_beta_sea: [f32; 3],
    /// Mie scattering coefficient at sea level, per metre.
    pub mie_beta_sea: f32,
    /// Rayleigh density scale height, metres.
    pub rayleigh_scale_height_m: f32,
    /// Mie density scale height, metres.
    pub mie_scale_height_m: f32,
    /// Mie phase-function asymmetry (Henyey-Greenstein g).
    pub mie_g: f32,
    /// Planet radius, metres.
    pub planet_radius_m: f64,
    /// Top of the modelled atmosphere above the surface, metres.
    pub atmosphere_top_m: f32,
}

impl AtmosphereParams {
    pub fn earth_like() -> AtmosphereParams {
        AtmosphereParams {
            rayleigh_beta_sea: [5.8e-6, 13.5e-6, 33.1e-6],
            mie_beta_sea: 4.0e-6,
            rayleigh_scale_height_m: 8500.0,
            mie_scale_height_m: 1200.0,
            mie_g: 0.76,
            planet_radius_m: 6_371_000.0,
            atmosphere_top_m: 100_000.0,
        }
    }

    /// Exponential density factor at an altitude for a scale height.
    pub fn density_factor(altitude_m: f32, scale_height_m: f32) -> f32 {
        (-altitude_m.max(0.0) / scale_height_m).exp()
    }

    pub fn rayleigh_beta_at(&self, altitude_m: f32) -> [f32; 3] {
        let f = Self::density_factor(altitude_m, self.rayleigh_scale_height_m);
        [
            self.rayleigh_beta_sea[0] * f,
            self.rayleigh_beta_sea[1] * f,
            self.rayleigh_beta_sea[2] * f,
        ]
    }

    pub fn mie_beta_at(&self, altitude_m: f32) -> f32 {
        self.mie_beta_sea * Self::density_factor(altitude_m, self.mie_scale_height_m)
    }

    /// Vertical optical depth from an altitude to space, Rayleigh,
    /// per channel: integral of beta(z) dz for exponential density
    /// is beta_sea * H * exp(-alt/H). Dimensionless.
    pub fn rayleigh_optical_depth_up(&self, altitude_m: f32) -> [f32; 3] {
        let f = Self::density_factor(altitude_m, self.rayleigh_scale_height_m)
            * self.rayleigh_scale_height_m;
        [
            self.rayleigh_beta_sea[0] * f,
            self.rayleigh_beta_sea[1] * f,
            self.rayleigh_beta_sea[2] * f,
        ]
    }

    /// Distance to the geometric horizon from an eye altitude.
    pub fn horizon_distance_m(&self, eye_altitude_m: f64) -> f64 {
        let r = self.planet_radius_m;
        let h = eye_altitude_m.max(0.0);
        ((r + h) * (r + h) - r * r).sqrt()
    }

    /// Horizon dip below the local horizontal, radians.
    pub fn horizon_dip_rad(&self, eye_altitude_m: f64) -> f64 {
        let r = self.planet_radius_m;
        let h = eye_altitude_m.max(0.0);
        (r / (r + h)).acos()
    }

    /// How far the surface drops below the tangent plane at a
    /// ground distance (curvature drop), metres. Parabolic
    /// approximation, accurate for distances << planet radius.
    pub fn curvature_drop_m(&self, distance_m: f64) -> f64 {
        distance_m * distance_m / (2.0 * self.planet_radius_m)
    }

    /// Rayleigh phase function, cos_theta = cos(scattering angle).
    pub fn phase_rayleigh(cos_theta: f32) -> f32 {
        3.0 / (16.0 * std::f32::consts::PI) * (1.0 + cos_theta * cos_theta)
    }

    /// Mie phase function (Henyey-Greenstein).
    pub fn phase_mie(&self, cos_theta: f32) -> f32 {
        let g = self.mie_g;
        let denom = 1.0 + g * g - 2.0 * g * cos_theta;
        (1.0 - g * g) / (4.0 * std::f32::consts::PI * denom.powf(1.5))
    }
}
