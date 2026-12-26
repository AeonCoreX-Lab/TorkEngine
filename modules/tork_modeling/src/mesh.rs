//! Indexed triangle mesh: positions, normals, indices.

use crate::math::*;
use std::collections::HashMap;

/// Triangle mesh. Invariants expected by the helpers here:
/// `normals.len() == positions.len()`, `indices.len() % 3 == 0`, every
/// index `< positions.len()`, counter-clockwise winding seen from
/// outside (so signed volume is positive for a closed mesh).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub indices: Vec<u32>,
}

impl Mesh {
    pub fn new() -> Self { Self::default() }

    pub fn vertex_count(&self) -> usize { self.positions.len() }
    pub fn triangle_count(&self) -> usize { self.indices.len() / 3 }
    pub fn is_empty(&self) -> bool { self.indices.is_empty() }

    /// Push a vertex, returning its index.
    pub fn push_vertex(&mut self, pos: Vec3, normal: Vec3) -> u32 {
        self.positions.push(pos);
        self.normals.push(normal);
        (self.positions.len() - 1) as u32
    }

    pub fn push_triangle(&mut self, a: u32, b: u32, c: u32) {
        self.indices.extend_from_slice(&[a, b, c]);
    }

    /// Signed volume via the divergence theorem (sum of signed
    /// tetrahedra against the origin). Positive for outward winding;
    /// meaningful only for (nearly) closed meshes.
    pub fn signed_volume(&self) -> f32 {
        let mut v = 0.0f64;
        for tri in self.indices.chunks_exact(3) {
            let a = self.positions[tri[0] as usize];
            let b = self.positions[tri[1] as usize];
            let c = self.positions[tri[2] as usize];
            let a64 = [a[0] as f64, a[1] as f64, a[2] as f64];
            let b64 = [b[0] as f64, b[1] as f64, b[2] as f64];
            let c64 = [c[0] as f64, c[1] as f64, c[2] as f64];
            let cx = b64[1] * c64[2] - b64[2] * c64[1];
            let cy = b64[2] * c64[0] - b64[0] * c64[2];
            let cz = b64[0] * c64[1] - b64[1] * c64[0];
            v += (a64[0] * cx + a64[1] * cy + a64[2] * cz) / 6.0;
        }
        v as f32
    }

    pub fn volume(&self) -> f32 { self.signed_volume().abs() }

    /// Total triangle surface area.
    pub fn surface_area(&self) -> f32 {
        let mut area = 0.0f32;
        for tri in self.indices.chunks_exact(3) {
            let a = self.positions[tri[0] as usize];
            let b = self.positions[tri[1] as usize];
            let c = self.positions[tri[2] as usize];
            area += 0.5 * length(cross(sub(b, a), sub(c, a)));
        }
        area
    }

    pub fn bounds(&self) -> Aabb { Aabb::from_points(&self.positions) }

    /// Area-weighted smooth normals recomputed from positions/indices.
    /// Vertices shared between faces get averaged normals; duplicated
    /// vertices (e.g. box corners) keep flat shading.
    pub fn recompute_normals(&mut self) {
        let mut acc = vec![[0.0f32; 3]; self.positions.len()];
        for tri in self.indices.chunks_exact(3) {
            let (ia, ib, ic) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            let n = cross(
                sub(self.positions[ib], self.positions[ia]),
                sub(self.positions[ic], self.positions[ia]),
            );
            for i in [ia, ib, ic] { acc[i] = add(acc[i], n); }
        }
        self.normals = acc.into_iter().map(normalize).collect();
    }

    /// Apply an affine transform, returning a new mesh. Mirroring
    /// transforms (negative determinant) flip triangle winding so the
    /// outside stays outside.
    pub fn transformed(&self, t: &Transform) -> Mesh {
        let mut out = Mesh {
            positions: self.positions.iter().map(|p| t.apply_point(*p)).collect(),
            normals: self.normals.iter().map(|n| t.apply_normal(*n)).collect(),
            indices: self.indices.clone(),
        };
        if t.determinant() < 0.0 {
            for tri in out.indices.chunks_exact_mut(3) { tri.swap(1, 2); }
        }
        out
    }

    pub fn translated(&self, offset: Vec3) -> Mesh {
        self.transformed(&Transform::translation(offset))
    }

    /// Append another mesh (vertices are duplicated, not welded).
    pub fn merge(&mut self, other: &Mesh) {
        let base = self.positions.len() as u32;
        self.positions.extend_from_slice(&other.positions);
        self.normals.extend_from_slice(&other.normals);
        self.indices.extend(other.indices.iter().map(|i| i + base));
    }

    /// True when every undirected edge is shared by exactly two
    /// triangles — a cheap closed-manifold check (does not verify
    /// consistent winding or absence of self-intersection).
    pub fn is_closed(&self) -> bool {
        if self.indices.is_empty() { return false; }
        let mut edges: HashMap<(u32, u32), u32> = HashMap::new();
        for tri in self.indices.chunks_exact(3) {
            for (a, b) in [(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])] {
                let key = if a < b { (a, b) } else { (b, a) };
                *edges.entry(key).or_insert(0) += 1;
            }
        }
        edges.values().all(|&count| count == 2)
    }

    /// Structural sanity: matching normal count, indices in range,
    /// finite positions.
    pub fn validate(&self) -> Result<(), String> {
        if self.normals.len() != self.positions.len() {
            return Err(format!(
                "normals {} != positions {}",
                self.normals.len(),
                self.positions.len()
            ));
        }
        if self.indices.len() % 3 != 0 {
            return Err("index count is not a multiple of 3".into());
        }
        if let Some(&i) = self.indices.iter().find(|&&i| i as usize >= self.positions.len()) {
            return Err(format!("index {i} out of range"));
        }
        if self.positions.iter().flatten().any(|v| !v.is_finite()) {
            return Err("non-finite position".into());
        }
        Ok(())
    }
}
