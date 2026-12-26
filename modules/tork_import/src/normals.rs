//! Smooth normal generation (area-weighted) and UV flipping, shared
//! by the native backends.

use crate::scene::Mesh;

/// Fill `mesh.normals` with area-weighted smooth normals computed
/// from positions + triangle indices. Degenerate triangles contribute
/// nothing; isolated vertices get +Y so the result is always usable.
pub fn generate_smooth_normals(mesh: &mut Mesh) {
    let mut acc = vec![[0.0f32; 3]; mesh.positions.len()];
    for tri in mesh.indices.chunks_exact(3) {
        let (a, b, c) = (
            mesh.positions[tri[0] as usize],
            mesh.positions[tri[1] as usize],
            mesh.positions[tri[2] as usize],
        );
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        // Cross product magnitude is 2x triangle area: area weighting.
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        for &i in tri {
            let s = &mut acc[i as usize];
            s[0] += n[0];
            s[1] += n[1];
            s[2] += n[2];
        }
    }
    mesh.normals = acc
        .into_iter()
        .map(|n| {
            let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            if len > 1e-12 {
                [n[0] / len, n[1] / len, n[2] / len]
            } else {
                [0.0, 1.0, 0.0]
            }
        })
        .collect();
}

pub fn flip_uv_v(mesh: &mut Mesh) {
    for uv in &mut mesh.uvs {
        uv[1] = 1.0 - uv[1];
    }
}
