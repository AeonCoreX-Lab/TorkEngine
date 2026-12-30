//! Foliage deepening: layered wind gusts, distance LOD fade for
//! alpha-card trees, wrap translucency. Ideas studied from
//! WickedEngine vegetation and Dagor-style flora LOD; own code.

fn hash2(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343) ^ (y as u32).wrapping_mul(0xd816_3841);
    h ^= h >> 13; h = h.wrapping_mul(0xcb3a_2646); h ^= h >> 16;
    (h & 0xffff) as f32 / 65535.0
}

/// Wind strength at a world position/time: travelling gust fronts
/// (low frequency) + per-tree phase jitter + leaf flutter (high
/// frequency, small). Returns a multiplier around 1.
pub fn wind_gust(pos: [f32; 2], time: f32, wind_dir: [f32; 2]) -> f32 {
    let along = pos[0] * wind_dir[0] + pos[1] * wind_dir[1];
    let gust = 0.5 + 0.5 * ((along * 0.045) - time * 0.9).sin();
    let gust = gust * gust;
    let jitter = hash2(pos[0] as i32, pos[1] as i32) * 6.2831;
    let flutter = 0.08 * (time * 7.0 + jitter).sin();
    0.55 + 0.75 * gust + flutter
}

/// Bend offset for a foliage vertex: quadratic with height so
/// trunks stay planted and canopies move (kills rigid-tree look).
pub fn bend_offset(height01: f32, gust: f32, stiffness: f32) -> f32 {
    let h = height01.clamp(0.0, 1.0);
    h * h * gust / stiffness.max(0.1)
}

/// Alpha-scissor threshold for LOD cross-fade: raise threshold
/// with distance so cards thin out instead of popping; hashed
/// per-instance in shader for stochastic fade.
pub fn lod_alpha_threshold(dist: f32, fade_start: f32, fade_end: f32) -> f32 {
    if dist <= fade_start { return 0.35; }
    if dist >= fade_end { return 0.95; }
    0.35 + 0.6 * (dist - fade_start) / (fade_end - fade_start).max(0.001)
}

/// Wrap diffuse for leaf translucency: light wraps around the
/// leaf, strongest when looking toward the sun through foliage.
pub fn leaf_translucency(ndotl: f32, view_dot_light: f32, wrap: f32) -> f32 {
    let wrapped = ((ndotl + wrap) / (1.0 + wrap)).clamp(0.0, 1.0);
    let back = (-view_dot_light).clamp(0.0, 1.0).powf(3.0);
    (wrapped * 0.4 + back * 0.6).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn gust_varies_in_space_and_time() {
        let a = wind_gust([0.0,0.0], 0.0, [1.0,0.0]);
        let b = wind_gust([60.0,0.0], 0.0, [1.0,0.0]);
        assert!((a-b).abs() > 0.05);
        assert!(a > 0.3 && a < 1.6);
    }
    #[test] fn trunk_planted_canopy_moves() {
        assert_eq!(bend_offset(0.0, 1.0, 1.0), 0.0);
        assert!(bend_offset(1.0, 1.0, 1.0) > bend_offset(0.5, 1.0, 1.0) * 3.0);
    }
    #[test] fn lod_threshold_monotonic() {
        assert!(lod_alpha_threshold(10.0, 40.0, 120.0) < lod_alpha_threshold(80.0, 40.0, 120.0));
        assert!(lod_alpha_threshold(80.0, 40.0, 120.0) < lod_alpha_threshold(200.0, 40.0, 120.0));
    }
    #[test] fn backlit_leaf_glows() {
        assert!(leaf_translucency(-0.5, -1.0, 0.6) > leaf_translucency(-0.5, 1.0, 0.6));
    }
}
