//! Ambient-cube directional irradiance (McTaggart 2004 idea, own
//! implementation): six axis-aligned irradiance values per probe
//! cell. Chosen over spherical harmonics for the clipmap path
//! because it trilinear-filters and compresses trivially and only
//! the three faces facing a normal are ever sampled.

use crate::math::Vec3;

/// Face order: +X, -X, +Y, -Y, +Z, -Z.
pub const FACE_AXES: [Vec3; 6] = [
    Vec3 { x: 1.0, y: 0.0, z: 0.0 },
    Vec3 { x: -1.0, y: 0.0, z: 0.0 },
    Vec3 { x: 0.0, y: 1.0, z: 0.0 },
    Vec3 { x: 0.0, y: -1.0, z: 0.0 },
    Vec3 { x: 0.0, y: 0.0, z: 1.0 },
    Vec3 { x: 0.0, y: 0.0, z: -1.0 },
];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AmbientCube {
    pub faces: [Vec3; 6],
}

impl AmbientCube {
    pub const ZERO: Self = Self { faces: [Vec3::ZERO; 6] };

    pub fn constant(c: Vec3) -> Self {
        Self { faces: [c; 6] }
    }

    /// Irradiance for a surface normal: squared-component weighting
    /// of the three facing faces (the classic ambient-cube resolve).
    /// A constant cube resolves to that constant for any normal.
    pub fn sample(&self, normal: Vec3) -> Vec3 {
        let n = normal.normalized();
        let w = [n.x * n.x, n.y * n.y, n.z * n.z];
        let fx = if n.x >= 0.0 { self.faces[0] } else { self.faces[1] };
        let fy = if n.y >= 0.0 { self.faces[2] } else { self.faces[3] };
        let fz = if n.z >= 0.0 { self.faces[4] } else { self.faces[5] };
        fx * w[0] + fy * w[1] + fz * w[2]
    }

    pub fn lerp(self, other: Self, t: f32) -> Self {
        let mut faces = [Vec3::ZERO; 6];
        for i in 0..6 {
            faces[i] = self.faces[i] * (1.0 - t) + other.faces[i] * t;
        }
        Self { faces }
    }

    pub fn scale(self, s: f32) -> Self {
        let mut faces = [Vec3::ZERO; 6];
        for i in 0..6 {
            faces[i] = self.faces[i] * s;
        }
        Self { faces }
    }

    pub fn mean_luminance(&self) -> f32 {
        self.faces.iter().map(|f| f.luminance()).sum::<f32>() / 6.0
    }
}
