//! Water deepening: Beer-Lambert depth absorption, shoreline +
//! crest foam, Schlick fresnel, distance detail-normal fade.
//! Ideas studied from Filament refraction/transparent shading
//! and open FFT-ocean practice; own code. Pairs with tork_ocean.

/// Transmitted colour through water depth: red absorbed first,
/// giving natural teal depth instead of flat blue.
pub fn depth_absorption(depth_m: f32, absorption: [f32; 3]) -> [f32; 3] {
    absorption.map(|a| (-a.max(0.0) * depth_m.max(0.0)).exp())
}
pub const CLEAR_WATER_ABSORPTION: [f32; 3] = [0.45, 0.12, 0.06];

/// Foam factor: shoreline band (shallow depth) + wave-crest
/// (Jacobian/height threshold), animated breakup by noise value.
pub fn foam_factor(depth_m: f32, crest: f32, breakup: f32) -> f32 {
    let shore = (1.0 - (depth_m / 0.35).clamp(0.0, 1.0)).powf(1.5);
    let crest_f = ((crest - 0.75) / 0.25).clamp(0.0, 1.0);
    ((shore.max(crest_f)) * (0.55 + 0.45 * breakup.clamp(0.0, 1.0))).clamp(0.0, 1.0)
}

/// Schlick fresnel for water (F0 = 0.02): grazing angles mirror
/// the sky, looking down sees into the pond.
pub fn water_fresnel(view_dot_normal: f32) -> f32 {
    let f0 = 0.02f32;
    f0 + (1.0 - f0) * (1.0 - view_dot_normal.clamp(0.0, 1.0)).powf(5.0)
}

/// Detail normal strength fades with distance to avoid sparkle
/// aliasing on mobile; geometric waves carry far field.
pub fn detail_normal_strength(dist_m: f32) -> f32 {
    (1.0 / (1.0 + dist_m.max(0.0) * 0.03)).clamp(0.08, 1.0)
}

/// Underwater fog colour blend by view distance through water.
pub fn underwater_blend(dist_m: f32, clarity: f32) -> f32 {
    (1.0 - (-dist_m.max(0.0) * clarity.max(0.01)).exp()).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn red_absorbed_first() {
        let t = depth_absorption(3.0, CLEAR_WATER_ABSORPTION);
        assert!(t[0] < t[1] && t[1] < t[2]);
        assert_eq!(depth_absorption(0.0, CLEAR_WATER_ABSORPTION), [1.0;3]);
    }
    #[test] fn foam_at_shore_and_crest() {
        assert!(foam_factor(0.02, 0.0, 1.0) > 0.8);
        assert!(foam_factor(2.0, 0.0, 1.0) < 0.01);
        assert!(foam_factor(2.0, 1.0, 1.0) > 0.9);
    }
    #[test] fn fresnel_grazing_reflects() {
        assert!(water_fresnel(0.0) > 0.95);
        assert!(water_fresnel(1.0) < 0.03);
    }
    #[test] fn detail_fades_with_distance() {
        assert!(detail_normal_strength(2.0) > detail_normal_strength(80.0) * 3.0);
    }
}
