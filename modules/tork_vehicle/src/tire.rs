//! Tire force model: Pacejka-style magic-formula curves with
//! brush-model combined-slip weighting and multi-sample contact
//! patch averaging. Implemented from the published curve family;
//! coefficients are our own simcade tuning, not measured tire data.

use crate::math::clamp;

#[derive(Clone, Copy, Debug)]
pub struct TireConfig {
    /// Magic-formula shape factors, longitudinal (slip ratio input).
    pub b_long: f32,
    pub c_long: f32,
    pub e_long: f32,
    /// Lateral (slip angle in radians input).
    pub b_lat: f32,
    pub c_lat: f32,
    pub e_lat: f32,
    /// Peak friction multiplier relative to surface mu.
    pub peak: f32,
    pub radius_m: f32,
    pub inertia_kg_m2: f32,
    /// Contact-patch samples averaged per wheel (1..=7, odd).
    pub patch_samples: usize,
}

impl Default for TireConfig {
    fn default() -> Self {
        TireConfig {
            b_long: 11.0,
            c_long: 1.65,
            e_long: 0.15,
            b_lat: 9.0,
            c_lat: 1.45,
            e_lat: 0.25,
            peak: 1.0,
            radius_m: 0.33,
            inertia_kg_m2: 1.1,
            patch_samples: 3,
        }
    }
}

/// Pacejka magic formula, normalised: returns roughly -1..=1 with
/// the peak near `peak_x` for the default coefficients. `x` is slip
/// ratio (longitudinal) or slip angle in radians (lateral).
pub fn pacejka(x: f32, b: f32, c: f32, e: f32) -> f32 {
    let bx = b * x;
    (c * (bx - e * (bx - bx.atan())).atan()).sin()
}

/// Combined-slip tire force for one contact sample.
///
/// `kappa`: longitudinal slip ratio (drive positive).
/// `alpha`: lateral slip angle, radians; positive when the wheel's
/// velocity points left of where it faces, so the force pushes right
/// (negative lateral). Returns (fx, fy) in newtons in wheel frame
/// (x forward, y left). The brush weighting scales both components
/// so the resultant never exceeds the friction limit `mu * fz`,
/// preserving the slip direction — the standard friction-ellipse
/// behaviour of a brush model at saturation.
pub fn combined_slip_force(cfg: &TireConfig, kappa: f32, alpha: f32, fz: f32, mu: f32) -> (f32, f32) {
    if fz <= 0.0 || mu <= 0.0 {
        return (0.0, 0.0);
    }
    let limit = mu * cfg.peak * fz;
    let fx = pacejka(kappa, cfg.b_long, cfg.c_long, cfg.e_long) * limit;
    let fy = -pacejka(alpha, cfg.b_lat, cfg.c_lat, cfg.e_lat) * limit;
    let mag = (fx * fx + fy * fy).sqrt();
    if mag > limit && mag > 0.0 {
        let s = limit / mag;
        (fx * s, fy * s)
    } else {
        (fx, fy)
    }
}

/// Multi-contact patch averaging: the patch is sampled at several
/// points across its width with a parabolic load distribution; each
/// sample sees a slightly different slip angle (patch twist under
/// yaw/steer, modelled as `alpha_spread` radians across the patch).
/// Averaging softens the peak the way a real patch does instead of
/// a single point contact snapping at saturation.
pub fn patch_force(
    cfg: &TireConfig,
    kappa: f32,
    alpha: f32,
    alpha_spread: f32,
    fz: f32,
    mu: f32,
) -> (f32, f32) {
    let n = cfg.patch_samples.clamp(1, 7);
    if n == 1 {
        return combined_slip_force(cfg, kappa, alpha, fz, mu);
    }
    let mut fx = 0.0f32;
    let mut fy = 0.0f32;
    let mut wsum = 0.0f32;
    for i in 0..n {
        // t in -1..=1 across the patch.
        let t = (i as f32 / (n - 1) as f32) * 2.0 - 1.0;
        let w = 1.0 - 0.55 * t * t; // parabolic-ish load share
        let (sx, sy) = combined_slip_force(cfg, kappa, alpha + alpha_spread * t, fz * w, mu);
        fx += sx;
        fy += sy;
        wsum += w;
    }
    // Samples carried fz*w each; renormalise to the full load.
    (fx / wsum, fy / wsum)
}

/// Grip factor from tire temperature: peak at `optimal_c`, falling
/// off cold and overheated. Returns ~0.72..=1.0.
pub fn temperature_grip_factor(temp_c: f32, optimal_c: f32) -> f32 {
    let d = (temp_c - optimal_c) / 55.0;
    clamp(1.0 - 0.28 * d * d, 0.72, 1.0)
}

/// Grip factor from wear 0 (new) .. 1 (worn out): ~1.0 .. 0.78.
pub fn wear_grip_factor(wear: f32) -> f32 {
    1.0 - 0.22 * clamp(wear, 0.0, 1.0)
}
