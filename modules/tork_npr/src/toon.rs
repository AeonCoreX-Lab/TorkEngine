//! Two- and three-tone toon ramps.
//!
//! The classic anime look replaces the smooth Lambert term with a
//! small number of flat tones separated by a (optionally softened)
//! threshold on `dot(normal, light_dir)`, remapped from `[-1, 1]`
//! to `[0, 1]` ("half-Lambert") so artists can place the terminator.

use crate::vec3::{clamp, clamp01, smoothstep, Rgb, Vec3};

/// Half-Lambert term in `[0, 1]`; 0.5 is the geometric terminator.
pub fn half_lambert(normal: Vec3, light_dir: Vec3) -> f32 {
    let n = normal.normalize_or(Vec3::new(0.0, 0.0, 1.0));
    let l = light_dir.normalize_or(Vec3::new(0.0, 0.0, 1.0));
    clamp01(n.dot(l) * 0.5 + 0.5)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TwoTone {
    /// Half-Lambert value where shadow flips to lit.
    pub threshold: f32,
    /// Width of the softened edge around `threshold` (0 = hard cut).
    pub softness: f32,
    /// Brightness multiplier of the shadow tone, in `[0, 1]`.
    pub shadow_level: f32,
}
impl Default for TwoTone {
    fn default() -> Self {
        Self { threshold: 0.5, softness: 0.02, shadow_level: 0.55 }
    }
}
impl TwoTone {
    pub fn sanitised(self) -> Self {
        Self {
            threshold: clamp01(self.threshold),
            softness: clamp(self.softness, 0.0, 0.5),
            shadow_level: clamp01(self.shadow_level),
        }
    }
    /// 0 = fully shadow tone, 1 = fully lit tone.
    pub fn lit_factor(&self, half_lambert: f32) -> f32 {
        let s = self.sanitised();
        smoothstep(s.threshold - s.softness, s.threshold + s.softness, clamp01(half_lambert))
    }
    /// Brightness multiplier in `[shadow_level, 1]`.
    pub fn shade(&self, half_lambert: f32) -> f32 {
        let s = self.sanitised();
        s.shadow_level + (1.0 - s.shadow_level) * s.lit_factor(half_lambert)
    }
    /// Lit tone is `base`; shadow tone is `base` pulled halfway
    /// toward `shadow_tint` (cool/blue shadow is the anime norm)
    /// and scaled by `shadow_level`.
    pub fn shade_color(&self, base: Rgb, shadow_tint: Rgb, half_lambert: f32) -> Rgb {
        let lit = self.lit_factor(half_lambert);
        let shadow = base.mix(shadow_tint, 0.5).scale(self.sanitised().shadow_level);
        shadow.mix(base, lit)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThreeTone {
    /// Half-Lambert boundary between deep shadow and mid tone.
    pub threshold_dark: f32,
    /// Boundary between mid tone and lit tone. Kept `>= threshold_dark`.
    pub threshold_lit: f32,
    pub softness: f32,
    pub dark_level: f32,
    pub mid_level: f32,
}
impl Default for ThreeTone {
    fn default() -> Self {
        Self {
            threshold_dark: 0.35,
            threshold_lit: 0.55,
            softness: 0.02,
            dark_level: 0.4,
            mid_level: 0.7,
        }
    }
}
impl ThreeTone {
    pub fn sanitised(self) -> Self {
        let dark = clamp01(self.threshold_dark);
        Self {
            threshold_dark: dark,
            threshold_lit: clamp01(self.threshold_lit).max(dark),
            softness: clamp(self.softness, 0.0, 0.5),
            dark_level: clamp01(self.dark_level),
            mid_level: clamp01(self.mid_level).max(clamp01(self.dark_level)),
        }
    }
    /// Which flat tone a fragment lands in: 0 dark, 1 mid, 2 lit.
    /// Uses the hard thresholds, ignoring softness (for masks/debug).
    pub fn tone_index(&self, half_lambert: f32) -> u8 {
        let s = self.sanitised();
        let h = clamp01(half_lambert);
        if h < s.threshold_dark {
            0
        } else if h < s.threshold_lit {
            1
        } else {
            2
        }
    }
    /// Brightness multiplier, softened at both boundaries. Monotonic
    /// non-decreasing in `half_lambert` by construction.
    pub fn shade(&self, half_lambert: f32) -> f32 {
        let s = self.sanitised();
        let h = clamp01(half_lambert);
        let to_mid = smoothstep(s.threshold_dark - s.softness, s.threshold_dark + s.softness, h);
        let to_lit = smoothstep(s.threshold_lit - s.softness, s.threshold_lit + s.softness, h);
        let mid = s.dark_level + (s.mid_level - s.dark_level) * to_mid;
        mid + (1.0 - mid) * to_lit
    }
    pub fn shade_color(&self, base: Rgb, half_lambert: f32) -> Rgb {
        base.scale(self.shade(half_lambert))
    }
}
