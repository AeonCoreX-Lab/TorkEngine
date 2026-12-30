//! Post deepening: GTAO-style horizon AO reference, multi-bounce
//! AO tint, ACES filmic fit, eye-adaptation exposure. Ideas
//! studied from Filament/XeGTAO and O3DE Atom display mapper;
//! own code.

/// Horizon-based AO for one slice: integrate visibility between
/// the two horizon angles around the view direction.
/// `horizons` are (left, right) horizon angles in radians
/// relative to the surface normal plane; returns 0..1 visibility.
pub fn horizon_visibility(h_left: f32, h_right: f32, falloff: f32) -> f32 {
    let arc = (h_right - h_left).clamp(0.0, std::f32::consts::PI);
    let vis = arc / std::f32::consts::PI;
    vis.powf(falloff.max(0.1)).clamp(0.0, 1.0)
}

/// Multi-bounce AO: coloured bounce keeps occluded areas from
/// going flat black/plastic — the "toy set" look killer.
pub fn multibounce_ao(ao: f32, albedo: [f32; 3]) -> [f32; 3] {
    let a = ao.clamp(0.0, 1.0);
    albedo.map(|c| {
        let bounce = c * (1.0 - a) * 0.35;
        (a + bounce).clamp(0.0, 1.0)
    })
}

/// ACES filmic approximation (Krzysztof Narkowicz fit), HDR in,
/// display-referred out. Exposure applied before the curve so
/// white foliage rolls off instead of blowing to pure white.
pub fn aces_tonemap(hdr: [f32; 3], exposure: f32) -> [f32; 3] {
    hdr.map(|x| {
        let x = (x * exposure.max(0.0)).max(0.0);
        ((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14)).clamp(0.0, 1.0)
    })
}

/// Eye adaptation: exposure eases toward the value that puts
/// average log-luminance at middle grey, rate-limited per second
/// so entering a shaded habitat does not pump.
pub struct EyeAdaptation { pub exposure: f32 }
impl EyeAdaptation {
    pub fn new() -> Self { Self { exposure: 1.0 } }
    pub fn update(&mut self, avg_log_luminance: f32, dt: f32) -> f32 {
        let target = (0.18f32.ln() - avg_log_luminance).exp().clamp(0.25, 4.0);
        let rate = 1.0 - (-dt.max(0.0) * 1.5).exp();
        self.exposure += (target - self.exposure) * rate;
        self.exposure
    }
}
impl Default for EyeAdaptation { fn default() -> Self { Self::new() } }

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn open_sky_full_visibility() {
        assert!((horizon_visibility(-1.57, 1.57, 1.0) - 1.0).abs() < 0.01);
        assert!(horizon_visibility(-0.2, 0.2, 1.0) < 0.2);
    }
    #[test] fn multibounce_lifts_colour_not_black() {
        let out = multibounce_ao(0.0, [0.2, 0.6, 0.2]);
        assert!(out[1] > out[0] && out[1] > 0.1);
        assert_eq!(multibounce_ao(1.0, [0.5;3]), [1.0;3]);
    }
    #[test] fn aces_rolls_off_highlights() {
        let hi = aces_tonemap([8.0;3], 0.85);
        assert!(hi[0] < 1.0 && hi[0] > 0.9);
        let mid = aces_tonemap([0.18;3], 1.0);
        assert!(mid[0] > 0.1 && mid[0] < 0.35);
    }
    #[test] fn adaptation_is_gradual_and_bounded() {
        let mut e = EyeAdaptation::new();
        let v = e.update(-4.0, 0.016);
        assert!(v > 1.0 && v < 1.2);
        for _ in 0..600 { e.update(-4.0, 0.016); }
        assert!(e.exposure <= 4.0);
    }
}
