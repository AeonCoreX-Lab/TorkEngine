//! Hair highlight band (the flat "angel ring" / anisotropic band
//! on anime hair). A Kajiya-Kay style term — brightness peaks when
//! the half-vector is perpendicular to the hair strand tangent —
//! is then quantised into a band with soft edges so it reads as a
//! painted stripe rather than a physical specular.

use crate::vec3::{clamp, clamp01, smoothstep, Rgb, Vec3};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HairHighlight {
    /// Centre of the band on the `|dot(tangent, half)|` axis:
    /// 0 = band where strands are perpendicular to the half-vector.
    pub band_center: f32,
    /// Half-width of the band on that axis.
    pub band_width: f32,
    pub softness: f32,
    pub strength: f32,
    /// Shifts the band along the strand (artist control, e.g. to
    /// keep the ring near the top of the head). Added to the axis.
    pub shift: f32,
}
impl Default for HairHighlight {
    fn default() -> Self {
        Self { band_center: 0.15, band_width: 0.18, softness: 0.08, strength: 0.7, shift: 0.0 }
    }
}

impl HairHighlight {
    /// Kajiya-Kay axis value in `[0, 1]`: `sqrt(1 - dot(t, h)^2)`,
    /// 1 when the half-vector is perpendicular to the strand.
    /// Returns the complementary `|dot(t, h)|` form used by the
    /// band test: 0 at the highlight peak.
    pub fn axis(tangent: Vec3, view_dir: Vec3, light_dir: Vec3) -> f32 {
        let t = tangent.normalize_or(Vec3::new(0.0, 1.0, 0.0));
        let v = view_dir.normalize_or(Vec3::new(0.0, 0.0, 1.0));
        let l = light_dir.normalize_or(Vec3::new(0.0, 0.0, 1.0));
        let h = v.add(l).normalize_or(v);
        clamp01(t.dot(h).abs())
    }

    pub fn factor(&self, tangent: Vec3, view_dir: Vec3, light_dir: Vec3) -> f32 {
        let a = clamp01(Self::axis(tangent, view_dir, light_dir) + clamp(self.shift, -1.0, 1.0));
        let center = clamp01(self.band_center);
        let half = clamp(self.band_width, 0.0, 1.0);
        let soft = clamp(self.softness, 0.0, 0.5);
        // Band = rises at center-half, falls at center+half.
        let rise = smoothstep(center - half - soft, center - half + soft, a);
        let fall = 1.0 - smoothstep(center + half - soft, center + half + soft, a);
        clamp01(rise * fall) * clamp(self.strength, 0.0, 4.0)
    }

    pub fn apply(&self, base: Rgb, highlight: Rgb, tangent: Vec3, view_dir: Vec3, light_dir: Vec3) -> Rgb {
        base.add(highlight.scale(self.factor(tangent, view_dir, light_dir)))
    }
}
