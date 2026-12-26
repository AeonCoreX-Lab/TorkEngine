//! Small 2D (XZ-plane) geometry + deterministic RNG helpers.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub z: f32,
}
impl Vec2 {
    pub const ZERO: Self = Self::new(0.0, 0.0);
    pub const fn new(x: f32, z: f32) -> Self {
        Self { x, z }
    }
    pub fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.z + o.z)
    }
    pub fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.z - o.z)
    }
    pub fn scale(self, s: f32) -> Self {
        Self::new(self.x * finite(s), self.z * finite(s))
    }
    pub fn length(self) -> f32 {
        (finite(self.x).powi(2) + finite(self.z).powi(2)).sqrt()
    }
    pub fn distance(self, o: Self) -> f32 {
        self.sub(o).length()
    }
    pub fn normalize_or(self, fallback: Self) -> Self {
        let len = self.length();
        if len > 1e-6 {
            Self::new(self.x / len, self.z / len)
        } else {
            let fl = fallback.length();
            if fl > 1e-6 {
                Self::new(fallback.x / fl, fallback.z / fl)
            } else {
                Self::new(1.0, 0.0)
            }
        }
    }
    /// Right-hand perpendicular (for right-hand traffic lane offset):
    /// facing +Z, right is +X in a Y-up, X-right, Z-toward-viewer frame
    /// is convention-dependent; we fix ours: right of (x,z) is (-z, x)
    /// rotated so that heading east (+X) puts the lane to the south.
    pub fn right(self) -> Self {
        Self::new(-self.z, self.x)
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

/// Deterministic splitmix64 RNG. Same seed -> same city, on every
/// platform and run; no dependence on hash-map iteration order.
#[derive(Debug, Clone, Copy)]
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed ^ 0x9E37_79B9_7F4A_7C15)
    }
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// Uniform in `[0, 1)`.
    pub fn next_f32(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }
    pub fn range_f32(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.next_f32()
    }
    pub fn range_u32(&mut self, lo: u32, hi_exclusive: u32) -> u32 {
        if hi_exclusive <= lo {
            return lo;
        }
        lo + (self.next_u64() % (hi_exclusive - lo) as u64) as u32
    }
    /// Independent stream for one grid cell, so generation order
    /// does not affect the result.
    pub fn for_cell(seed: u64, x: i32, z: i32) -> Self {
        let mut h = seed ^ (x as u64).wrapping_mul(0xA24B_AED4_963E_E407);
        h ^= (z as u64).wrapping_mul(0x9FB2_1C65_1E98_DF25);
        Self::new(h)
    }
}
