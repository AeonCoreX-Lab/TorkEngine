//! Shadow deepening: practical cascade splits, texel snapping
//! (stable shadows, no swimming), PCSS penumbra sizing, slope-
//! scaled normal bias. Ideas studied from Filament CSM/PCSS and
//! WickedEngine cascaded PCF; own code.

/// Practical split scheme: blend logarithmic and uniform splits.
pub fn cascade_splits(near: f32, far: f32, count: usize, lambda: f32) -> Vec<f32> {
    let lambda = lambda.clamp(0.0, 1.0);
    (1..=count).map(|i| {
        let f = i as f32 / count as f32;
        let log = near * (far / near).powf(f);
        let uni = near + (far - near) * f;
        log * lambda + uni * (1.0 - lambda)
    }).collect()
}

/// Snap a light-space origin to shadow-map texels so cascades do
/// not shimmer when the camera moves sub-texel amounts.
pub fn texel_snap(origin: [f32; 2], cascade_extent: f32, map_size: u32) -> [f32; 2] {
    let texel = cascade_extent / map_size.max(1) as f32;
    origin.map(|v| (v / texel).floor() * texel)
}

/// PCSS penumbra radius in texels: grows with receiver-blocker
/// distance and light angular size; contact stays sharp.
pub fn pcss_penumbra_texels(receiver: f32, blocker: f32, light_radius: f32, texel_world: f32) -> f32 {
    if blocker <= 0.0 || receiver <= blocker { return 1.0; }
    let penumbra_world = (receiver - blocker) / blocker * light_radius;
    (penumbra_world / texel_world.max(1e-6)).clamp(1.0, 64.0)
}

/// Normal bias scaled by surface slope vs light: grazing surfaces
/// need more offset to avoid acne, facing surfaces almost none
/// (avoids peter-panning at animal feet).
pub fn normal_bias(ndotl: f32, texel_world: f32) -> f32 {
    let slope = (1.0 - ndotl.clamp(0.0, 1.0)).sqrt();
    texel_world * (0.5 + 2.0 * slope)
}

/// Cascade cross-fade weight near a split seam (0 = this cascade,
/// 1 = next), narrow band so cost stays one extra sample only
/// near seams.
pub fn cascade_fade(depth: f32, split: f32, band_fraction: f32) -> f32 {
    let band = split * band_fraction.clamp(0.0, 0.25);
    if band <= 0.0 { return 0.0; }
    ((depth - (split - band)) / band).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn splits_monotonic_and_end_at_far() {
        let s = cascade_splits(0.5, 200.0, 4, 0.65);
        assert!(s.windows(2).all(|w| w[0] < w[1]));
        assert!((s[3] - 200.0).abs() < 0.01);
        assert!(s[0] < 25.0, "near cascade stays tight: {}", s[0]);
    }
    #[test] fn snap_is_texel_aligned_and_stable() {
        let a = texel_snap([10.021, 5.001], 40.0, 2048);
        let b = texel_snap([10.025, 5.005], 40.0, 2048);
        assert_eq!(a, b);
    }
    #[test] fn pcss_contact_sharp_far_soft() {
        assert_eq!(pcss_penumbra_texels(5.0, 5.0, 0.5, 0.02), 1.0);
        assert!(pcss_penumbra_texels(20.0, 5.0, 0.5, 0.02) > 10.0);
    }
    #[test] fn bias_grows_at_grazing() {
        assert!(normal_bias(0.05, 0.02) > normal_bias(0.95, 0.02) * 2.0);
    }
    #[test] fn fade_band() {
        assert_eq!(cascade_fade(50.0, 100.0, 0.02), 0.0);
        assert_eq!(cascade_fade(100.0, 100.0, 0.02), 1.0);
    }
}
