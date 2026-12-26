//! Rim light: a fresnel-shaped edge glow, usually gated so it only
//! appears on the lit side (or deliberately on the shadow side for
//! a "backlit silhouette" look).

use crate::vec3::{clamp, clamp01, smoothstep, Rgb, Vec3};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RimLight {
    /// Fresnel exponent; higher = thinner rim.
    pub power: f32,
    /// Rim values below this are cut to zero (crisp anime edge).
    pub threshold: f32,
    /// Softness of that cut.
    pub softness: f32,
    pub strength: f32,
    /// 1 = rim only where the light hits, 0 = everywhere,
    /// -1 = only on the shadow side.
    pub light_gate: f32,
}
impl Default for RimLight {
    fn default() -> Self {
        Self { power: 3.0, threshold: 0.55, softness: 0.05, strength: 0.6, light_gate: 1.0 }
    }
}

impl RimLight {
    /// Raw fresnel term `pow(1 - |dot(n, v)|, power)` in `[0, 1]`.
    pub fn fresnel(normal: Vec3, view_dir: Vec3, power: f32) -> f32 {
        let n = normal.normalize_or(Vec3::new(0.0, 0.0, 1.0));
        let v = view_dir.normalize_or(Vec3::new(0.0, 0.0, 1.0));
        let base = clamp01(1.0 - n.dot(v).abs());
        base.powf(clamp(power, 0.1, 32.0))
    }

    /// Final rim factor in `[0, strength]`. `view_dir` points from
    /// the surface toward the camera, `light_dir` toward the light.
    pub fn factor(&self, normal: Vec3, view_dir: Vec3, light_dir: Vec3) -> f32 {
        let n = normal.normalize_or(Vec3::new(0.0, 0.0, 1.0));
        let l = light_dir.normalize_or(Vec3::new(0.0, 0.0, 1.0));
        let f = Self::fresnel(n, view_dir, self.power);
        let soft = clamp(self.softness, 0.0, 0.5);
        let cut = smoothstep(
            clamp01(self.threshold) - soft,
            clamp01(self.threshold) + soft,
            f,
        );
        let gate_amount = clamp(self.light_gate, -1.0, 1.0);
        let lit_side = clamp01(n.dot(l) * 0.5 + 0.5);
        // gate 1 -> lit_side, gate 0 -> 1, gate -1 -> 1 - lit_side
        let gate = if gate_amount >= 0.0 {
            1.0 - gate_amount * (1.0 - lit_side)
        } else {
            1.0 + gate_amount * lit_side
        };
        clamp01(cut * gate) * clamp(self.strength, 0.0, 4.0)
    }

    pub fn apply(&self, base: Rgb, rim_color: Rgb, normal: Vec3, view_dir: Vec3, light_dir: Vec3) -> Rgb {
        base.add(rim_color.scale(self.factor(normal, view_dir, light_dir)))
    }
}
