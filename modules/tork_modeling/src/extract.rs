//! Mesh extraction from an SDF: marching tetrahedra over a regular
//! grid. Each grid cube is split into 6 tetrahedra around the
//! (0,0,0)-(1,1,1) diagonal; the same diagonal in every cube keeps
//! face triangulations consistent between neighbours, so the result
//! is watertight (vertices welded by grid-edge identity).
//!
//! Marching tetrahedra needs no 256-entry case table: a tet has 4
//! corners, classified inside (d < 0) or outside, giving 0, 1, 2 or 3
//! inside corners — a single triangle for 1/3, a quad (2 triangles)
//! for 2. Vertices are linearly interpolated along tet edges.
//! Normals come from the SDF gradient, not the faceting.

use crate::math::*;
use crate::mesh::Mesh;
use crate::sdf::Sdf;
use std::collections::HashMap;

/// Grid resolution for extraction: cells per axis. Higher = finer,
/// cost grows cubically. 48 is a reasonable editor default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridSpec {
    pub cells: [usize; 3],
}

impl GridSpec {
    pub fn uniform(cells: usize) -> Self { Self { cells: [cells.max(1); 3] } }
}

/// Extract a mesh of `sdf`'s zero set inside `bounds` (pad the bounds
/// a little so the surface does not touch the grid edge — touching
/// leaves the mesh open there). Returns an empty mesh when the shape
/// does not intersect the grid.
pub fn extract_mesh(sdf: &Sdf, bounds: Aabb, grid: GridSpec) -> Mesh {
    let cells = grid.cells;
    let size = bounds.size();
    let step = [
        size[0] / cells[0] as f32,
        size[1] / cells[1] as f32,
        size[2] / cells[2] as f32,
    ];
    let dims = [cells[0] + 1, cells[1] + 1, cells[2] + 1];

    // Sample the field once per grid vertex.
    let mut field = vec![0.0f32; dims[0] * dims[1] * dims[2]];
    let idx = |x: usize, y: usize, z: usize| (z * dims[1] + y) * dims[0] + x;
    for z in 0..dims[2] {
        for y in 0..dims[1] {
            for x in 0..dims[0] {
                let p = [
                    bounds.min[0] + step[0] * x as f32,
                    bounds.min[1] + step[1] * y as f32,
                    bounds.min[2] + step[2] * z as f32,
                ];
                field[idx(x, y, z)] = sdf.eval(p);
            }
        }
    }
    let corner_pos = |x: usize, y: usize, z: usize| -> Vec3 {
        [
            bounds.min[0] + step[0] * x as f32,
            bounds.min[1] + step[1] * y as f32,
            bounds.min[2] + step[2] * z as f32,
        ]
    };

    // Cube corners, bit pattern x + 2y + 4z.
    const CORNERS: [(usize, usize, usize); 8] = [
        (0, 0, 0), (1, 0, 0), (0, 1, 0), (1, 1, 0),
        (0, 0, 1), (1, 0, 1), (0, 1, 1), (1, 1, 1),
    ];
    // 6 tets around the 0-7 diagonal.
    const TETS: [[usize; 4]; 6] = [
        [0, 1, 3, 7], [0, 1, 5, 7], [0, 5, 4, 7],
        [0, 4, 6, 7], [0, 6, 2, 7], [0, 2, 3, 7],
    ];

    let mut mesh = Mesh::new();
    // Weld by grid-edge identity: a crossing on the edge between grid
    // vertices i and j is the same vertex from every tet sharing that
    // edge, and is always interpolated in canonical (low-id to
    // high-id) direction so the position is bit-identical.
    let mut weld: HashMap<(u32, u32), u32> = HashMap::new();
    let mut vertex_for = |mesh: &mut Mesh, key: (u32, u32), p: Vec3| -> u32 {
        if let Some(&i) = weld.get(&key) { return i; }
        let i = mesh.push_vertex(p, sdf.normal(p));
        weld.insert(key, i);
        i
    };

    for z in 0..cells[2] {
        for y in 0..cells[1] {
            for x in 0..cells[0] {
                let mut pos = [[0.0f32; 3]; 8];
                let mut val = [0.0f32; 8];
                let mut gid = [0u32; 8];
                for (i, (dx, dy, dz)) in CORNERS.iter().enumerate() {
                    pos[i] = corner_pos(x + dx, y + dy, z + dz);
                    val[i] = field[idx(x + dx, y + dy, z + dz)];
                    gid[i] = idx(x + dx, y + dy, z + dz) as u32;
                }
                for tet in TETS {
                    polygonise_tet(
                        &mut mesh, &mut vertex_for,
                        tet.map(|c| pos[c]), tet.map(|c| val[c]), tet.map(|c| gid[c]),
                    );
                }
            }
        }
    }
    mesh
}

/// Convenience: extract over the SDF's own bounds, padded by one cell
/// diagonal-ish margin so the surface closes inside the grid.
pub fn extract_auto(sdf: &Sdf, cells_per_axis: usize) -> Mesh {
    let bounds = sdf.bounds();
    let size = bounds.size();
    let longest = size[0].max(size[1]).max(size[2]).max(1e-6);
    let pad = longest / cells_per_axis.max(1) as f32 * 1.5;
    extract_mesh(sdf, bounds.padded(pad), GridSpec::uniform(cells_per_axis))
}

fn polygonise_tet(
    mesh: &mut Mesh,
    vertex_for: &mut impl FnMut(&mut Mesh, (u32, u32), Vec3) -> u32,
    pos: [Vec3; 4],
    val: [f32; 4],
    gid: [u32; 4],
) {
    let inside: Vec<usize> = (0..4).filter(|&i| val[i] < 0.0).collect();
    let outside: Vec<usize> = (0..4).filter(|&i| val[i] >= 0.0).collect();
    if inside.is_empty() || outside.is_empty() { return; }

    // Interpolated crossing point on edge i-j, with its weld key.
    // Interpolation always runs low-grid-id -> high-grid-id.
    let cross = |i: usize, j: usize| -> ((u32, u32), Vec3) {
        let (lo, hi) = if gid[i] < gid[j] { (i, j) } else { (j, i) };
        let t = val[lo] / (val[lo] - val[hi]);
        ((gid[lo], gid[hi]), lerp(pos[lo], pos[hi], t.clamp(0.0, 1.0)))
    };
    let centroid = |set: &[usize]| -> Vec3 {
        let mut c = [0.0f32; 3];
        for &i in set { c = add(c, pos[i]); }
        scale(c, 1.0 / set.len() as f32)
    };
    // Outward direction reference: from inside centroid to outside.
    let outward = sub(centroid(&outside), centroid(&inside));

    let mut emit = |mesh: &mut Mesh, pts: [((u32, u32), Vec3); 3]| {
        let n = cross3(sub(pts[1].1, pts[0].1), sub(pts[2].1, pts[0].1));
        let pts = if dot(n, outward) < 0.0 { [pts[0], pts[2], pts[1]] } else { pts };
        let a = vertex_for(mesh, pts[0].0, pts[0].1);
        let b = vertex_for(mesh, pts[1].0, pts[1].1);
        let c = vertex_for(mesh, pts[2].0, pts[2].1);
        if a != b && b != c && a != c { mesh.push_triangle(a, b, c); }
    };

    match inside.len() {
        1 => {
            let i = inside[0];
            let pts = [cross(i, outside[0]), cross(i, outside[1]), cross(i, outside[2])];
            emit(mesh, pts);
        }
        3 => {
            let o = outside[0];
            let pts = [cross(o, inside[0]), cross(o, inside[1]), cross(o, inside[2])];
            emit(mesh, pts);
        }
        2 => {
            // Quad: crossings on the 4 inside-outside edges.
            let (i0, i1) = (inside[0], inside[1]);
            let (o0, o1) = (outside[0], outside[1]);
            let p00 = cross(i0, o0);
            let p01 = cross(i0, o1);
            let p11 = cross(i1, o1);
            let p10 = cross(i1, o0);
            emit(mesh, [p00, p01, p11]);
            emit(mesh, [p00, p11, p10]);
        }
        _ => unreachable!(),
    }
}

fn cross3(a: Vec3, b: Vec3) -> Vec3 { crate::math::cross(a, b) }
