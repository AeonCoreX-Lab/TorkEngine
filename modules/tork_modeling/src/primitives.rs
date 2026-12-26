//! Parametric primitives, centred on the origin, Y-up.
//! All are closed, outward-wound meshes.

use crate::math::*;
use crate::mesh::Mesh;
use std::f32::consts::TAU;

/// Axis-aligned box of the given full size, flat-shaded (24 vertices).
pub fn box_mesh(size: Vec3) -> Mesh {
    let h = scale(size, 0.5);
    // (normal, four corners CCW seen from outside)
    let faces: [(Vec3, [Vec3; 4]); 6] = [
        ([1.0, 0.0, 0.0], [[h[0], -h[1], h[2]], [h[0], -h[1], -h[2]], [h[0], h[1], -h[2]], [h[0], h[1], h[2]]]),
        ([-1.0, 0.0, 0.0], [[-h[0], -h[1], -h[2]], [-h[0], -h[1], h[2]], [-h[0], h[1], h[2]], [-h[0], h[1], -h[2]]]),
        ([0.0, 1.0, 0.0], [[-h[0], h[1], h[2]], [h[0], h[1], h[2]], [h[0], h[1], -h[2]], [-h[0], h[1], -h[2]]]),
        ([0.0, -1.0, 0.0], [[-h[0], -h[1], -h[2]], [h[0], -h[1], -h[2]], [h[0], -h[1], h[2]], [-h[0], -h[1], h[2]]]),
        ([0.0, 0.0, 1.0], [[-h[0], -h[1], h[2]], [h[0], -h[1], h[2]], [h[0], h[1], h[2]], [-h[0], h[1], h[2]]]),
        ([0.0, 0.0, -1.0], [[h[0], -h[1], -h[2]], [-h[0], -h[1], -h[2]], [-h[0], h[1], -h[2]], [h[0], h[1], -h[2]]]),
    ];
    let mut mesh = Mesh::new();
    for (normal, corners) in faces {
        let base = mesh.vertex_count() as u32;
        for c in corners { mesh.push_vertex(c, normal); }
        mesh.push_triangle(base, base + 1, base + 2);
        mesh.push_triangle(base, base + 2, base + 3);
    }
    mesh
}

/// UV sphere. `segments` around Y, `rings` pole to pole (both clamped
/// to sane minimums). Smooth analytic normals.
pub fn sphere(radius: f32, segments: usize, rings: usize) -> Mesh {
    let segments = segments.max(3);
    let rings = rings.max(2);
    let mut mesh = Mesh::new();
    // Grid including duplicated seam column and pole rows; degenerate
    // pole triangles are skipped below by index construction.
    for ring in 0..=rings {
        let phi = std::f32::consts::PI * ring as f32 / rings as f32; // 0 at +Y
        let (sp, cp) = phi.sin_cos();
        for seg in 0..=segments {
            let theta = TAU * seg as f32 / segments as f32;
            let (st, ct) = theta.sin_cos();
            let dir = [sp * ct, cp, sp * st];
            mesh.push_vertex(scale(dir, radius), dir);
        }
    }
    let cols = segments + 1;
    for ring in 0..rings {
        for seg in 0..segments {
            let a = (ring * cols + seg) as u32;
            let b = a + 1;
            let c = a + cols as u32;
            let d = c + 1;
            if ring > 0 { mesh.push_triangle(a, b, c); }
            if ring + 1 < rings { mesh.push_triangle(b, d, c); }
        }
    }
    mesh
}

/// Shared side+cap builder for cylinder/cone-like solids of revolution
/// with possibly different top/bottom radii. `top_radius == 0` gives a
/// cone apex (still a ring of coincident vertices, closed by the side).
fn frustum(radius_bottom: f32, radius_top: f32, height: f32, segments: usize) -> Mesh {
    let segments = segments.max(3);
    let hy = height * 0.5;
    let slope = (radius_bottom - radius_top) / height.max(f32::EPSILON);
    let mut mesh = Mesh::new();

    // Side rings (bottom, top), duplicated seam column.
    for (radius, y) in [(radius_bottom, -hy), (radius_top, hy)] {
        for seg in 0..=segments {
            let theta = TAU * seg as f32 / segments as f32;
            let (st, ct) = theta.sin_cos();
            let normal = normalize([ct, slope, st]);
            mesh.push_vertex([radius * ct, y, radius * st], normal);
        }
    }
    let cols = segments + 1;
    for seg in 0..segments {
        let a = seg as u32;
        let b = a + 1;
        let c = a + cols as u32;
        let d = c + 1;
        mesh.push_triangle(a, c, b);
        mesh.push_triangle(b, c, d);
    }

    // Caps as fans with flat normals (skipped when radius is ~0).
    for (radius, y, normal, flip) in [
        (radius_bottom, -hy, [0.0, -1.0, 0.0], false),
        (radius_top, hy, [0.0, 1.0, 0.0], true),
    ] {
        if radius <= f32::EPSILON { continue; }
        let center = mesh.push_vertex([0.0, y, 0.0], normal);
        let ring_start = mesh.vertex_count() as u32;
        for seg in 0..segments {
            let theta = TAU * seg as f32 / segments as f32;
            let (st, ct) = theta.sin_cos();
            mesh.push_vertex([radius * ct, y, radius * st], normal);
        }
        for seg in 0..segments {
            let a = ring_start + seg as u32;
            let b = ring_start + ((seg + 1) % segments) as u32;
            if flip { mesh.push_triangle(center, b, a); } else { mesh.push_triangle(center, a, b); }
        }
    }
    mesh
}

/// Cylinder along Y, capped both ends.
pub fn cylinder(radius: f32, height: f32, segments: usize) -> Mesh {
    frustum(radius, radius, height, segments)
}

/// Cone along Y: base at -height/2, apex at +height/2.
pub fn cone(radius: f32, height: f32, segments: usize) -> Mesh {
    frustum(radius, 0.0, height, segments)
}
