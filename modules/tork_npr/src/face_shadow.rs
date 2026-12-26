//! SDF face-shadow thresholding.
//!
//! Anime faces shade badly from geometry normals (nose shadows,
//! jagged terminator). The standard fix paints a signed-distance-
//! style gradient texture over the face: the texture value says
//! "how far the light must swing before this texel falls into
//! shadow". As the light orbits, a single threshold sweeps across
//! the texture and the shadow edge follows the painted shapes.
//!
//! Convention used here (documented, ours): `sdf_sample` in
//! `[0, 1]`, where 0 is the side of the face that shadows last
//! when light comes from the character's left... concretely the
//! sample is compared against a threshold derived from the light
//! azimuth relative to the face forward axis:
//!
//! * light straight ahead  -> threshold 1.0 (whole face lit)
//! * light at 90 degrees   -> threshold 0.5 (half the gradient lit)
//! * light behind the head -> threshold 0.0 (whole face shadow)
//!
//! `side` selects which mirrored half of the texture is sampled
//! for a given light direction, matching the usual practice of
//! painting one half and mirroring it.

use crate::vec3::{clamp01, smoothstep, Vec3};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaceSide {
    /// Light comes from the character's left; sample as painted.
    Left,
    /// Light comes from the character's right; sample mirrored.
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SdfFaceShadow {
    /// Softness of the shadow edge in SDF-value units.
    pub softness: f32,
    /// Brightness multiplier in full face shadow, in `[0, 1]`.
    pub shadow_level: f32,
    /// Below this light elevation (dot with up) the SDF term fades
    /// out and the caller should fall back to the body ramp, since
    /// a top-down light has no meaningful azimuth. In `[-1, 1]`.
    pub azimuth_fade_dot: f32,
}
impl Default for SdfFaceShadow {
    fn default() -> Self {
        Self { softness: 0.03, shadow_level: 0.6, azimuth_fade_dot: 0.85 }
    }
}

impl SdfFaceShadow {
    /// Which texture half to sample for a light direction, given
    /// the face's right axis. `light_dir` points *toward* the light.
    pub fn side_for_light(face_right: Vec3, light_dir: Vec3) -> FaceSide {
        let r = face_right.normalize_or(Vec3::new(1.0, 0.0, 0.0));
        let l = light_dir.normalize_or(Vec3::new(0.0, 0.0, 1.0));
        if r.dot(l) >= 0.0 { FaceSide::Right } else { FaceSide::Left }
    }

    /// Mirror a U coordinate when sampling the opposite half.
    pub fn sample_u(u: f32, side: FaceSide) -> f32 {
        let u = clamp01(u);
        match side {
            FaceSide::Left => u,
            FaceSide::Right => 1.0 - u,
        }
    }

    /// Threshold in `[0, 1]` from the azimuth cosine
    /// `dot(face_forward, light_dir)` projected on the horizontal
    /// plane by the caller (or passed raw for a level light).
    pub fn threshold(azimuth_cos: f32) -> f32 {
        clamp01(crate::vec3::finite(azimuth_cos) * 0.5 + 0.5)
    }

    /// 1 = lit, 0 = shadow, for one texel.
    pub fn lit_factor(&self, sdf_sample: f32, azimuth_cos: f32) -> f32 {
        let soft = crate::vec3::clamp(self.softness, 0.0, 0.5);
        let t = Self::threshold(azimuth_cos);
        // Texels whose SDF value is below the threshold stay lit.
        1.0 - smoothstep(t - soft, t + soft, clamp01(sdf_sample))
    }

    /// Brightness multiplier in `[shadow_level, 1]`, faded toward 1
    /// when the light is near-vertical (azimuth meaningless).
    pub fn shade(&self, sdf_sample: f32, azimuth_cos: f32, light_up_dot: f32) -> f32 {
        let level = clamp01(self.shadow_level);
        let lit = self.lit_factor(sdf_sample, azimuth_cos);
        let base = level + (1.0 - level) * lit;
        let fade_start = crate::vec3::clamp(self.azimuth_fade_dot, 0.0, 1.0);
        let vertical = smoothstep(fade_start, 1.0, light_up_dot.abs().clamp(0.0, 1.0));
        base + (1.0 - base) * vertical
    }
}
