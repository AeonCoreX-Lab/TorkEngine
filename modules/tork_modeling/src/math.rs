//! Small vector / bounds / affine-transform helpers (own code, no deps).

pub type Vec3 = [f32; 3];

pub fn add(a: Vec3, b: Vec3) -> Vec3 { [a[0] + b[0], a[1] + b[1], a[2] + b[2]] }
pub fn sub(a: Vec3, b: Vec3) -> Vec3 { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] }
pub fn scale(a: Vec3, s: f32) -> Vec3 { [a[0] * s, a[1] * s, a[2] * s] }
pub fn dot(a: Vec3, b: Vec3) -> f32 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
pub fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub fn length(a: Vec3) -> f32 { dot(a, a).sqrt() }
pub fn normalize(a: Vec3) -> Vec3 {
    let l = length(a);
    if l <= f32::EPSILON { [0.0, 1.0, 0.0] } else { scale(a, 1.0 / l) }
}
pub fn lerp(a: Vec3, b: Vec3, t: f32) -> Vec3 { add(a, scale(sub(b, a), t)) }

/// Axis-aligned bounding box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Aabb {
    pub fn empty() -> Self {
        Self { min: [f32::INFINITY; 3], max: [f32::NEG_INFINITY; 3] }
    }
    pub fn from_points(points: &[Vec3]) -> Self {
        let mut b = Self::empty();
        for p in points { b.expand(*p); }
        b
    }
    pub fn expand(&mut self, p: Vec3) {
        for i in 0..3 {
            self.min[i] = self.min[i].min(p[i]);
            self.max[i] = self.max[i].max(p[i]);
        }
    }
    pub fn size(&self) -> Vec3 { sub(self.max, self.min) }
    pub fn center(&self) -> Vec3 { scale(add(self.min, self.max), 0.5) }
    pub fn is_empty(&self) -> bool { self.min[0] > self.max[0] }
    /// Grow by `pad` on every side (used to frame SDF extraction grids).
    pub fn padded(&self, pad: f32) -> Self {
        Self { min: sub(self.min, [pad; 3]), max: add(self.max, [pad; 3]) }
    }
}

/// Affine transform: `p' = basis * p + offset`, basis stored row-major
/// (`basis[row][col]`). Normals use the inverse-transpose.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub basis: [[f32; 3]; 3],
    pub offset: Vec3,
}

impl Transform {
    pub fn identity() -> Self {
        Self { basis: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], offset: [0.0; 3] }
    }
    pub fn translation(offset: Vec3) -> Self {
        let mut t = Self::identity();
        t.offset = offset;
        t
    }
    pub fn scaling(s: Vec3) -> Self {
        Self { basis: [[s[0], 0.0, 0.0], [0.0, s[1], 0.0], [0.0, 0.0, s[2]]], offset: [0.0; 3] }
    }
    /// Rotation about a (not necessarily unit) axis, angle in radians
    /// (Rodrigues' formula).
    pub fn rotation(axis: Vec3, angle_rad: f32) -> Self {
        let [x, y, z] = normalize(axis);
        let (s, c) = angle_rad.sin_cos();
        let t = 1.0 - c;
        Self {
            basis: [
                [t * x * x + c, t * x * y - s * z, t * x * z + s * y],
                [t * x * y + s * z, t * y * y + c, t * y * z - s * x],
                [t * x * z - s * y, t * y * z + s * x, t * z * z + c],
            ],
            offset: [0.0; 3],
        }
    }
    pub fn with_offset(mut self, offset: Vec3) -> Self { self.offset = offset; self }

    pub fn apply_point(&self, p: Vec3) -> Vec3 {
        let b = &self.basis;
        [
            b[0][0] * p[0] + b[0][1] * p[1] + b[0][2] * p[2] + self.offset[0],
            b[1][0] * p[0] + b[1][1] * p[1] + b[1][2] * p[2] + self.offset[1],
            b[2][0] * p[0] + b[2][1] * p[1] + b[2][2] * p[2] + self.offset[2],
        ]
    }

    /// Transform a normal by the inverse-transpose of the basis
    /// (cofactor matrix / determinant), then renormalise. A negative
    /// determinant (mirroring) flips winding; callers that mirror must
    /// also flip triangle order — `Mesh::transformed` does this.
    pub fn apply_normal(&self, n: Vec3) -> Vec3 {
        let b = &self.basis;
        // Cofactors of the basis = det * inverse-transpose.
        let cof = [
            [b[1][1] * b[2][2] - b[1][2] * b[2][1],
             b[1][2] * b[2][0] - b[1][0] * b[2][2],
             b[1][0] * b[2][1] - b[1][1] * b[2][0]],
            [b[0][2] * b[2][1] - b[0][1] * b[2][2],
             b[0][0] * b[2][2] - b[0][2] * b[2][0],
             b[0][1] * b[2][0] - b[0][0] * b[2][1]],
            [b[0][1] * b[1][2] - b[0][2] * b[1][1],
             b[0][2] * b[1][0] - b[0][0] * b[1][2],
             b[0][0] * b[1][1] - b[0][1] * b[1][0]],
        ];
        normalize([
            cof[0][0] * n[0] + cof[0][1] * n[1] + cof[0][2] * n[2],
            cof[1][0] * n[0] + cof[1][1] * n[1] + cof[1][2] * n[2],
            cof[2][0] * n[0] + cof[2][1] * n[1] + cof[2][2] * n[2],
        ])
    }

    pub fn determinant(&self) -> f32 {
        let b = &self.basis;
        b[0][0] * (b[1][1] * b[2][2] - b[1][2] * b[2][1])
            - b[0][1] * (b[1][0] * b[2][2] - b[1][2] * b[2][0])
            + b[0][2] * (b[1][0] * b[2][1] - b[1][1] * b[2][0])
    }
}
