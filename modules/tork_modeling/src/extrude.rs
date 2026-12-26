//! Polygon extrusion and lathe/revolve construction.

use crate::math::*;
use crate::mesh::Mesh;
use std::f32::consts::TAU;

#[derive(Clone, Debug, PartialEq)]
pub enum ModelingError {
    /// Fewer than 3 polygon points, or a degenerate (zero-area) polygon.
    DegeneratePolygon,
    /// Ear clipping could not triangulate (self-intersecting polygon?).
    TriangulationFailed,
    /// Lathe profile with <2 points or a negative radius.
    InvalidProfile,
    InvalidParameter(&'static str),
}

impl std::fmt::Display for ModelingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DegeneratePolygon => write!(f, "degenerate polygon"),
            Self::TriangulationFailed => write!(f, "polygon triangulation failed"),
            Self::InvalidProfile => write!(f, "invalid lathe profile"),
            Self::InvalidParameter(what) => write!(f, "invalid parameter: {what}"),
        }
    }
}
impl std::error::Error for ModelingError {}

fn signed_area_2d(poly: &[[f32; 2]]) -> f32 {
    let mut a = 0.0;
    for i in 0..poly.len() {
        let p = poly[i];
        let q = poly[(i + 1) % poly.len()];
        a += p[0] * q[1] - q[0] * p[1];
    }
    a * 0.5
}

/// Ear-clipping triangulation of a simple polygon (either winding).
/// Returns triangles as index triples into `poly`, CCW in XY.
pub fn triangulate_polygon(poly: &[[f32; 2]]) -> Result<Vec<[u32; 3]>, ModelingError> {
    if poly.len() < 3 { return Err(ModelingError::DegeneratePolygon); }
    let area = signed_area_2d(poly);
    if area.abs() <= f32::EPSILON { return Err(ModelingError::DegeneratePolygon); }
    // Working order, normalised to CCW.
    let mut idx: Vec<usize> = (0..poly.len()).collect();
    if area < 0.0 { idx.reverse(); }

    let cross2 = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| -> f32 {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let in_tri = |p: [f32; 2], a: [f32; 2], b: [f32; 2], c: [f32; 2]| -> bool {
        cross2(a, b, p) > 0.0 && cross2(b, c, p) > 0.0 && cross2(c, a, p) > 0.0
    };

    let mut tris = Vec::with_capacity(poly.len() - 2);
    let mut guard = 0usize;
    while idx.len() > 3 {
        guard += 1;
        if guard > poly.len() * poly.len() + 16 {
            return Err(ModelingError::TriangulationFailed);
        }
        let mut clipped = false;
        for i in 0..idx.len() {
            let prev = idx[(i + idx.len() - 1) % idx.len()];
            let cur = idx[i];
            let next = idx[(i + 1) % idx.len()];
            let (a, b, c) = (poly[prev], poly[cur], poly[next]);
            if cross2(a, b, c) <= 0.0 { continue; } // reflex or collinear
            let blocked = idx.iter().any(|&j| {
                j != prev && j != cur && j != next && in_tri(poly[j], a, b, c)
            });
            if blocked { continue; }
            tris.push([prev as u32, cur as u32, next as u32]);
            idx.remove(i);
            clipped = true;
            break;
        }
        if !clipped { return Err(ModelingError::TriangulationFailed); }
    }
    tris.push([idx[0] as u32, idx[1] as u32, idx[2] as u32]);
    Ok(tris)
}

/// Extrude a simple 2D polygon (XY plane) along +Z by `depth`,
/// starting at z=0. Caps are ear-clipped; sides are quads. The polygon
/// may be CW or CCW; the result is always outward-wound and closed.
/// `depth` must be positive.
pub fn extrude_polygon(poly: &[[f32; 2]], depth: f32) -> Result<Mesh, ModelingError> {
    if depth <= 0.0 { return Err(ModelingError::InvalidParameter("depth must be > 0")); }
    let tris = triangulate_polygon(poly)?;
    // Normalised CCW order for side construction.
    let mut order: Vec<usize> = (0..poly.len()).collect();
    if signed_area_2d(poly) < 0.0 { order.reverse(); }

    let mut mesh = Mesh::new();
    // Caps (flat normals, duplicated vertices).
    for (z, normal, flip) in [(0.0f32, [0.0, 0.0, -1.0], true), (depth, [0.0, 0.0, 1.0], false)] {
        let base = mesh.vertex_count() as u32;
        for p in poly { mesh.push_vertex([p[0], p[1], z], normal); }
        for t in &tris {
            if flip {
                mesh.push_triangle(base + t[0], base + t[2], base + t[1]);
            } else {
                mesh.push_triangle(base + t[0], base + t[1], base + t[2]);
            }
        }
    }
    // Sides.
    for i in 0..order.len() {
        let a2 = poly[order[i]];
        let b2 = poly[order[(i + 1) % order.len()]];
        let edge = [b2[0] - a2[0], b2[1] - a2[1]];
        // Outward normal of a CCW polygon edge (rotate edge by -90°).
        let normal = normalize([edge[1], -edge[0], 0.0]);
        let base = mesh.vertex_count() as u32;
        mesh.push_vertex([a2[0], a2[1], 0.0], normal);
        mesh.push_vertex([b2[0], b2[1], 0.0], normal);
        mesh.push_vertex([b2[0], b2[1], depth], normal);
        mesh.push_vertex([a2[0], a2[1], depth], normal);
        mesh.push_triangle(base, base + 1, base + 2);
        mesh.push_triangle(base, base + 2, base + 3);
    }
    Ok(mesh)
}

/// Lathe/revolve: sweep a profile of `[radius, y]` points around the Y
/// axis. Profile should run bottom-to-top for outward winding; ends
/// with radius > 0 are capped with a fan to the axis, ends on the axis
/// (radius 0) close naturally. Smooth normals via recompute (cap fans
/// share the rim vertices, so rims shade slightly soft — documented
/// limit).
pub fn lathe(profile: &[[f32; 2]], segments: usize) -> Result<Mesh, ModelingError> {
    if profile.len() < 2 || profile.iter().any(|p| p[0] < 0.0 || !p[0].is_finite() || !p[1].is_finite()) {
        return Err(ModelingError::InvalidProfile);
    }
    let segments = segments.max(3);
    let mut mesh = Mesh::new();
    for p in profile {
        for seg in 0..=segments {
            let theta = TAU * seg as f32 / segments as f32;
            let (st, ct) = theta.sin_cos();
            mesh.push_vertex([p[0] * ct, p[1], p[0] * st], [ct, 0.0, st]);
        }
    }
    let cols = segments + 1;
    for row in 0..profile.len() - 1 {
        for seg in 0..segments {
            let a = (row * cols + seg) as u32;
            let b = a + 1;
            let c = a + cols as u32;
            let d = c + 1;
            mesh.push_triangle(a, c, b);
            mesh.push_triangle(b, c, d);
        }
    }
    // End caps.
    for (row, flip) in [(0usize, false), (profile.len() - 1, true)] {
        let p = profile[row];
        if p[0] <= f32::EPSILON { continue; }
        let center = mesh.push_vertex([0.0, p[1], 0.0], [0.0, if flip { -1.0 } else { 1.0 }, 0.0]);
        for seg in 0..segments {
            let a = (row * cols + seg) as u32;
            let b = a + 1;
            if flip { mesh.push_triangle(center, b, a); } else { mesh.push_triangle(center, a, b); }
        }
    }
    mesh.recompute_normals();
    Ok(mesh)
}
