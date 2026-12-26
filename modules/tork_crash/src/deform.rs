//! Vertex impact deformation with permanent dent accumulation.

use std::ops::{Add, Mul, Sub};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 0.0 };

    pub fn new(x: f32, y: f32, z: f32) -> Vec3 {
        Vec3 { x, y, z }
    }
    pub fn length(self) -> f32 {
        (self.x * self.x + self.y * self.y + self.z * self.z).sqrt()
    }
    pub fn normalized(self) -> Vec3 {
        let l = self.length();
        if l > 1e-12 {
            self * (1.0 / l)
        } else {
            Vec3::ZERO
        }
    }
    pub fn distance(self, o: Vec3) -> f32 {
        (self - o).length()
    }
}

impl Add for Vec3 {
    type Output = Vec3;
    fn add(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}
impl Sub for Vec3 {
    type Output = Vec3;
    fn sub(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}
impl Mul<f32> for Vec3 {
    type Output = Vec3;
    fn mul(self, s: f32) -> Vec3 {
        Vec3::new(self.x * s, self.y * s, self.z * s)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CrashVertex {
    /// Undamaged position, body-local metres.
    pub rest: Vec3,
    /// Permanent dent displacement from rest.
    pub offset: Vec3,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ImpactReport {
    /// Vertices inside the impact radius that moved.
    pub affected: usize,
    /// Largest single-vertex dent depth after this impact.
    pub max_dent_m: f32,
    /// Sum of displacement actually added (after clamping), a
    /// rough absorbed-energy proxy for audio/particles.
    pub absorbed: f32,
}

/// A deformable body panel / vehicle shell vertex set.
#[derive(Clone, Debug)]
pub struct DeformableBody {
    pub vertices: Vec<CrashVertex>,
    /// Hard clamp on any vertex's total dent depth, metres.
    pub max_dent_m: f32,
    /// 0 = soft (full depth), 1 = rigid (no dent). Scales depth.
    pub stiffness: f32,
}

impl DeformableBody {
    pub fn new(rest_positions: Vec<Vec3>, max_dent_m: f32, stiffness: f32) -> DeformableBody {
        DeformableBody {
            vertices: rest_positions
                .into_iter()
                .map(|rest| CrashVertex { rest, offset: Vec3::ZERO })
                .collect(),
            max_dent_m,
            stiffness: stiffness.clamp(0.0, 1.0),
        }
    }

    pub fn position(&self, index: usize) -> Vec3 {
        let v = &self.vertices[index];
        v.rest + v.offset
    }

    /// Apply one impact: vertices within `radius_m` of `point` are
    /// pushed along `direction` by `depth_m`, scaled by a smooth
    /// quadratic falloff and by (1 - stiffness). Dents accumulate
    /// permanently; each vertex's total offset is clamped to
    /// `max_dent_m`. Positions are body-local.
    pub fn apply_impact(
        &mut self,
        point: Vec3,
        direction: Vec3,
        radius_m: f32,
        depth_m: f32,
    ) -> ImpactReport {
        let mut report = ImpactReport::default();
        if radius_m <= 0.0 || depth_m <= 0.0 {
            return report;
        }
        let dir = direction.normalized();
        if dir == Vec3::ZERO {
            return report;
        }
        let depth = depth_m * (1.0 - self.stiffness);
        for v in &mut self.vertices {
            let d = (v.rest + v.offset).distance(point);
            if d >= radius_m {
                continue;
            }
            let falloff = (1.0 - d / radius_m).powi(2);
            let before = v.offset;
            let mut next = v.offset + dir * (depth * falloff);
            let len = next.length();
            if len > self.max_dent_m {
                next = next * (self.max_dent_m / len);
            }
            let added = (next - before).length();
            if added > 1e-9 {
                report.affected += 1;
                report.absorbed += added;
            }
            v.offset = next;
            report.max_dent_m = report.max_dent_m.max(next.length());
        }
        report
    }

    /// Total dent across all vertices (sum of offset lengths).
    pub fn total_dent(&self) -> f32 {
        self.vertices.iter().map(|v| v.offset.length()).sum()
    }

    /// Repair a fraction (0..1) of all dents: 1.0 restores rest
    /// positions exactly.
    pub fn repair(&mut self, fraction: f32) {
        let keep = 1.0 - fraction.clamp(0.0, 1.0);
        for v in &mut self.vertices {
            v.offset = v.offset * keep;
        }
    }
}
