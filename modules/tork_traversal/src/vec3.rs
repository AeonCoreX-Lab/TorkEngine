//! Minimal vector helpers. Total functions: non-finite input is
//! sanitised so a bad raycast can never NaN the character state.

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}
impl Vec3 {
    pub const ZERO: Self = Self::new(0.0, 0.0, 0.0);
    pub const UP: Self = Self::new(0.0, 1.0, 0.0);
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }
    pub fn dot(self, o: Self) -> f32 {
        finite(self.x) * finite(o.x) + finite(self.y) * finite(o.y) + finite(self.z) * finite(o.z)
    }
    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }
    pub fn horizontal_length(self) -> f32 {
        (finite(self.x).powi(2) + finite(self.z).powi(2)).sqrt()
    }
    pub fn normalize_or(self, fallback: Self) -> Self {
        let len = self.length();
        if len > 1e-6 && len.is_finite() {
            Self::new(self.x / len, self.y / len, self.z / len)
        } else {
            let fl = fallback.length();
            if fl > 1e-6 {
                Self::new(fallback.x / fl, fallback.y / fl, fallback.z / fl)
            } else {
                Self::UP
            }
        }
    }
    pub fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
    pub fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
    pub fn scale(self, s: f32) -> Self {
        let s = finite(s);
        Self::new(self.x * s, self.y * s, self.z * s)
    }
    /// Horizontal (XZ) projection, normalised; `fallback` if vertical.
    pub fn horizontal_dir(self, fallback: Self) -> Self {
        Self::new(self.x, 0.0, self.z).normalize_or(Self::new(fallback.x, 0.0, fallback.z))
    }
}

pub fn finite(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}
pub fn clamp(v: f32, lo: f32, hi: f32) -> f32 {
    finite(v).clamp(lo.min(hi), lo.max(hi))
}
pub fn clamp01(v: f32) -> f32 {
    clamp(v, 0.0, 1.0)
}
