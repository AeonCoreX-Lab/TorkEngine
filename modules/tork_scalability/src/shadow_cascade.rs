//! Directional shadow cascades: split placement, texel snapping
//! and slope-scaled bias.
//!
//! Public-doc study takeaway, own implementation: shadow quality
//! is mostly *placement*, not raw resolution. Three cheap rules
//! carry most of the visible win —
//! 1. cascade splits blend logarithmic/uniform spacing so near
//!    shadows (where the eye looks) get the texels;
//! 2. each cascade's orthographic centre is snapped to its own
//!    texel grid, so shadow edges stop swimming as the camera
//!    moves (the "shimmering fence" artefact);
//! 3. depth bias scales with texel size and surface slope, which
//!    removes acne without peter-panning contact shadows away.

/// Cascade layout tuning.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CascadeConfig {
    pub near_m: f32,
    pub far_m: f32,
    /// 1..=4 cascades.
    pub count: u32,
    /// 0 = uniform splits, 1 = logarithmic splits. ~0.7 suits
    /// outdoor scenes with a near subject.
    pub lambda: f32,
    /// Shadow map resolution (square texels) per cascade.
    pub resolution: u32,
    /// Fraction of each cascade's range used to cross-fade into
    /// the next, hiding the resolution step.
    pub fade_fraction: f32,
}

impl Default for CascadeConfig {
    fn default() -> Self {
        CascadeConfig {
            near_m: 0.5,
            far_m: 150.0,
            count: 4,
            lambda: 0.7,
            resolution: 2048,
            fade_fraction: 0.1,
        }
    }
}

impl CascadeConfig {
    pub fn sanitised(&self) -> CascadeConfig {
        let near = if self.near_m.is_finite() && self.near_m > 0.01 {
            self.near_m
        } else {
            0.5
        };
        let far = if self.far_m.is_finite() && self.far_m > near + 0.1 {
            self.far_m
        } else {
            near + 100.0
        };
        CascadeConfig {
            near_m: near,
            far_m: far,
            count: self.count.clamp(1, 4),
            lambda: if self.lambda.is_finite() {
                self.lambda.clamp(0.0, 1.0)
            } else {
                0.7
            },
            resolution: self.resolution.clamp(256, 8192),
            fade_fraction: if self.fade_fraction.is_finite() {
                self.fade_fraction.clamp(0.0, 0.5)
            } else {
                0.1
            },
        }
    }
}

/// One cascade's depth range and world-space texel size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cascade {
    pub index: u32,
    pub near_m: f32,
    pub far_m: f32,
    /// World metres covered by one shadow texel at the cascade's
    /// far edge (frustum width approximated from the split range;
    /// the renderer passes its real ortho width to
    /// [`snap_to_texel_grid`] / [`depth_bias`]).
    pub texel_world_m: f32,
}

/// Practical split scheme: blend of logarithmic and uniform
/// spacing. Returns `count` cascades covering `[near, far]`
/// contiguously, splits strictly increasing.
pub fn cascade_splits(config: &CascadeConfig) -> Vec<Cascade> {
    let c = config.sanitised();
    let n = c.count;
    let mut splits = Vec::with_capacity(n as usize + 1);
    splits.push(c.near_m);
    for i in 1..n {
        let f = i as f32 / n as f32;
        let log_split = c.near_m * (c.far_m / c.near_m).powf(f);
        let uniform_split = c.near_m + (c.far_m - c.near_m) * f;
        splits.push(c.lambda * log_split + (1.0 - c.lambda) * uniform_split);
    }
    splits.push(c.far_m);
    (0..n)
        .map(|i| {
            let (near_m, far_m) = (splits[i as usize], splits[i as usize + 1]);
            Cascade {
                index: i,
                near_m,
                far_m,
                texel_world_m: (far_m - near_m) / c.resolution as f32,
            }
        })
        .collect()
}

/// Which cascade shades a fragment at view depth `depth_m`.
/// Depths beyond the last cascade return `None` (unshadowed /
/// baked ambient takes over) instead of stretching texels.
pub fn cascade_for_depth(cascades: &[Cascade], depth_m: f32) -> Option<u32> {
    if !depth_m.is_finite() {
        return None;
    }
    cascades
        .iter()
        .find(|c| depth_m >= c.near_m && depth_m < c.far_m)
        .map(|c| c.index)
        .or_else(|| {
            cascades
                .last()
                .filter(|c| (depth_m - c.far_m).abs() < f32::EPSILON)
                .map(|c| c.index)
        })
}

/// Cross-fade weight toward the next cascade for a fragment in
/// `cascade` at `depth_m`: 0 through most of the range, ramping
/// to 1 across the fade band at its far edge. Last cascade: 0.
pub fn cascade_fade(cascades: &[Cascade], cascade: u32, depth_m: f32, fade_fraction: f32) -> f32 {
    let Some(c) = cascades.iter().find(|c| c.index == cascade) else {
        return 0.0;
    };
    if cascade as usize + 1 >= cascades.len() {
        return 0.0;
    }
    let range = c.far_m - c.near_m;
    let fade = (range * fade_fraction.clamp(0.0, 0.5)).max(1e-4);
    let t = (depth_m - (c.far_m - fade)) / fade;
    t.clamp(0.0, 1.0)
}

/// Snap a cascade centre (light-space XY, metres) to the texel
/// grid for an ortho frustum `ortho_width_m` wide rendered into
/// `resolution` texels. Snapped centres move in whole texels, so
/// the shadow map content is stable under camera motion.
pub fn snap_to_texel_grid(centre_xy: [f32; 2], ortho_width_m: f32, resolution: u32) -> [f32; 2] {
    if !ortho_width_m.is_finite() || ortho_width_m <= 0.0 || resolution == 0 {
        return centre_xy;
    }
    let texel = ortho_width_m / resolution as f32;
    [
        (centre_xy[0] / texel).round() * texel,
        (centre_xy[1] / texel).round() * texel,
    ]
}

/// Depth bias for a surface whose normal makes `n_dot_l` with the
/// light direction. Grazing surfaces (low `n_dot_l`) need more
/// bias; head-on surfaces need almost none, which keeps contact
/// shadows attached. `texel_world_m` scales bias to the cascade
/// so near cascades stay tight and far ones stay acne-free.
pub fn depth_bias(texel_world_m: f32, n_dot_l: f32) -> f32 {
    let texel = if texel_world_m.is_finite() && texel_world_m > 0.0 {
        texel_world_m
    } else {
        0.01
    };
    let slope = (1.0 - n_dot_l.clamp(0.0, 1.0)).max(0.0);
    texel * (0.5 + 2.0 * slope * slope)
}

/// Normal-offset distance (metres along the surface normal) —
/// the other half of acne control; offsets the sample point
/// instead of only biasing depth, which behaves better on
/// curved organic shapes (animals, foliage clumps).
pub fn normal_offset_m(texel_world_m: f32, n_dot_l: f32) -> f32 {
    let texel = if texel_world_m.is_finite() && texel_world_m > 0.0 {
        texel_world_m
    } else {
        0.01
    };
    texel * (1.0 - n_dot_l.clamp(0.0, 1.0)) * 1.5
}
