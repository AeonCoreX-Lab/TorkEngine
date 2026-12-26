//! Small vector / scalar helpers shared by the shading terms.
//! All helpers are total: non-finite input is sanitised instead of
//! propagating NaN into a colour.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self::new(0.0, 0.0, 0.0);
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }
    pub fn dot(self, o: Self) -> f32 {
        finite(self.x) * finite(o.x) + finite(self.y) * finite(o.y) + finite(self.z) * finite(o.z)
    }
    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }
    /// Unit vector, or `fallback` (itself normalised) when degenerate.
    pub fn normalize_or(self, fallback: Self) -> Self {
        let len = self.length();
        if len > 1e-6 && len.is_finite() {
            Self::new(self.x / len, self.y / len, self.z / len)
        } else {
            let fl = fallback.length();
            if fl > 1e-6 {
                Self::new(fallback.x / fl, fallback.y / fl, fallback.z / fl)
            } else {
                Self::new(0.0, 0.0, 1.0)
            }
        }
    }
    pub fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
    pub fn scale(self, s: f32) -> Self {
        let s = finite(s);
        Self::new(self.x * s, self.y * s, self.z * s)
    }
}

pub fn finite(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}
pub fn clamp01(v: f32) -> f32 {
    finite(v).clamp(0.0, 1.0)
}
pub fn clamp(v: f32, lo: f32, hi: f32) -> f32 {
    finite(v).clamp(lo.min(hi), lo.max(hi))
}
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    finite(a) + (finite(b) - finite(a)) * clamp01(t)
}
/// GLSL-style smoothstep; a degenerate (empty/inverted) edge pair
/// degrades to a hard step at `edge0` instead of dividing by zero.
pub fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let (e0, e1, x) = (finite(edge0), finite(edge1), finite(x));
    if (e1 - e0).abs() < 1e-6 {
        return if x >= e0 { 1.0 } else { 0.0 };
    }
    let t = clamp01((x - e0) / (e1 - e0));
    t * t * (3.0 - 2.0 * t)
}

/// Linear RGB colour, channels nominally in `[0, 1]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgb {
    pub r: f32,
    pub g: f32,
    pub b: f32,
}
impl Rgb {
    pub const fn new(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b }
    }
    pub fn scale(self, s: f32) -> Self {
        let s = finite(s).max(0.0);
        Self::new(self.r * s, self.g * s, self.b * s)
    }
    pub fn add(self, o: Self) -> Self {
        Self::new(self.r + o.r, self.g + o.g, self.b + o.b)
    }
    pub fn mix(self, o: Self, t: f32) -> Self {
        Self::new(lerp(self.r, o.r, t), lerp(self.g, o.g, t), lerp(self.b, o.b, t))
    }
    pub fn clamped(self) -> Self {
        Self::new(clamp01(self.r), clamp01(self.g), clamp01(self.b))
    }
}
