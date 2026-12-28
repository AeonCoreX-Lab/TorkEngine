//! Mesh voxelisation: bake a [`TriangleMesh`] into the sparse
//! SDF brick grid the cascade solver traces.
//!
//! Each voxel centre stores the exact signed distance to the mesh
//! (BVH closest-point query, pseudo-normal sign for closed
//! meshes) plus the closest triangle's albedo/emissive. Bricks
//! farther than the narrow band from the surface are not
//! allocated, matching the analytic-occluder bake, so a voxelised
//! mesh feeds `RadianceCascades3D` through the same `BrickGrid`
//! `IntervalScene` backend with no solver changes.
//!
//! Two distance modes:
//! - [`DistanceMode::Signed`]: closed, consistently wound meshes.
//!   Interior voxels are negative, probes buried in the mesh are
//!   classified/relocated correctly, and sphere tracing can start
//!   inside geometry and still report a hit.
//! - [`DistanceMode::Unsigned`]: open shells (foliage cards,
//!   terrain sheets, single-sided walls). Distance is always
//!   positive; the surface is a thin shell of near-zero voxels.
//!   Probes inside a shell's concavity are not detected as buried
//!   (there is no inside), which is the honest limit of shell
//!   geometry.
//!
//! Surface-voxel marking uses the conservative triangle-box SAT
//! test, so `surface_voxels` counts every voxel the surface
//! actually passes through, including thin triangles that fall
//! between voxel centres. The SDF itself is sampled at centres;
//! sphere tracing's hit epsilon (half a voxel) covers the gap.
//!
//! Own implementation; sources in `mesh.rs`.

use crate::brick::{BrickGrid, BRICK_EDGE};
use crate::math::Vec3;
use crate::mesh::{triangle_box_overlap, TriangleMesh};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DistanceMode {
    /// Pseudo-normal signed distance (closed meshes).
    #[default]
    Signed,
    /// Unsigned shell distance (open meshes).
    Unsigned,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoxeliseSettings {
    /// World position of the grid's minimum corner.
    pub origin: Vec3,
    pub voxel_size: f32,
    pub brick_dims: [usize; 3],
    /// Distances are stored accurately within this band of the
    /// surface; `<= 0` selects one brick diagonal.
    pub narrow_band: f32,
    pub mode: DistanceMode,
}

impl VoxeliseSettings {
    /// Settings that fit the mesh bounds plus `padding_voxels` of
    /// free space on every side (padding keeps surface bricks off
    /// the grid border so trilinear sampling has neighbours).
    pub fn fit(mesh: &TriangleMesh, voxel_size: f32, padding_voxels: usize) -> Self {
        let voxel_size = voxel_size.max(1e-6);
        let (lo, hi) = mesh.bounds();
        let pad = voxel_size * padding_voxels as f32;
        let origin = lo - Vec3::splat(pad);
        let size = (hi - lo) + Vec3::splat(pad * 2.0);
        let brick_world = voxel_size * BRICK_EDGE as f32;
        let dims = [
            ((size.x / brick_world).ceil() as usize).max(1),
            ((size.y / brick_world).ceil() as usize).max(1),
            ((size.z / brick_world).ceil() as usize).max(1),
        ];
        Self {
            origin,
            voxel_size,
            brick_dims: dims,
            narrow_band: 0.0,
            mode: DistanceMode::Signed,
        }
    }
}

/// What a voxelisation produced (cost/coverage accounting for the
/// editor and for budget checks before upload).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoxeliseStats {
    pub triangles: usize,
    pub allocated_bricks: usize,
    pub total_bricks: usize,
    /// Voxels the surface conservatively passes through (SAT test).
    pub surface_voxels: usize,
    /// Heap bytes of the brick grid (28 bytes/voxel uncompressed).
    pub memory_bytes: usize,
}

#[derive(Clone, Debug)]
pub struct VoxelisedMesh {
    pub grid: BrickGrid,
    pub stats: VoxeliseStats,
}

/// Voxelise `mesh` into a brick grid. Deterministic: same mesh and
/// settings produce byte-identical bricks (BVH order and brick
/// iteration are both sorted/stable).
pub fn voxelise_mesh(mesh: &TriangleMesh, settings: VoxeliseSettings) -> VoxelisedMesh {
    let mode = settings.mode;
    let grid = BrickGrid::build_with_sampler(
        settings.origin,
        settings.voxel_size,
        settings.brick_dims,
        settings.narrow_band,
        |p| {
            let (d, triangle) = match mode {
                DistanceMode::Signed => mesh.signed_distance(p),
                DistanceMode::Unsigned => mesh.unsigned_distance(p),
            };
            let tri = &mesh.triangles()[triangle];
            (d, tri.albedo, tri.emissive)
        },
    );

    // Conservative surface-voxel count: for each allocated brick,
    // SAT-test its voxels against BVH candidate triangles.
    let voxel = grid.voxel_size();
    let mut surface_voxels = 0usize;
    let mut candidates: Vec<usize> = Vec::new();
    for (coord, _brick) in grid.bricks() {
        let (brick_min, brick_max) = grid.brick_bounds(coord);
        mesh.query_box(brick_min, brick_max, &mut candidates);
        if candidates.is_empty() {
            continue;
        }
        for vz in 0..BRICK_EDGE {
            for vy in 0..BRICK_EDGE {
                for vx in 0..BRICK_EDGE {
                    let vmin = brick_min + Vec3::new(vx as f32, vy as f32, vz as f32) * voxel;
                    let vmax = vmin + Vec3::splat(voxel);
                    let hit = candidates
                        .iter()
                        .any(|&index| triangle_box_overlap(&mesh.triangles()[index], vmin, vmax));
                    if hit {
                        surface_voxels += 1;
                    }
                }
            }
        }
    }

    let stats = VoxeliseStats {
        triangles: mesh.triangle_count(),
        allocated_bricks: grid.allocated_bricks(),
        total_bricks: grid.total_bricks(),
        surface_voxels,
        memory_bytes: grid.memory_bytes(),
    };
    VoxelisedMesh { grid, stats }
}

/// Brick coordinates a GPU voxelisation dispatch must process:
/// every brick whose bounds, expanded by the narrow band, overlap
/// a triangle AABB. Conservative (AABB, not SAT) so no brick the
/// exact bake would allocate is missed; the shader computes exact
/// distances and may leave some bricks all-band, which sampling
/// treats identically to unallocated. Sorted for determinism.
pub fn candidate_bricks(
    mesh: &TriangleMesh,
    origin: Vec3,
    voxel_size: f32,
    brick_dims: [usize; 3],
    narrow_band: f32,
) -> Vec<[i32; 3]> {
    let brick_world = voxel_size.max(1e-6) * BRICK_EDGE as f32;
    let band = if narrow_band > 0.0 {
        narrow_band
    } else {
        brick_world * 3.0f32.sqrt()
    };
    let mut marked = vec![false; brick_dims[0] * brick_dims[1] * brick_dims[2]];
    let index = |x: usize, y: usize, z: usize| (z * brick_dims[1] + y) * brick_dims[0] + x;
    for tri in mesh.triangles() {
        let (lo, hi) = tri.bounds();
        let lo = lo - Vec3::splat(band);
        let hi = hi + Vec3::splat(band);
        let mut ranges = [[0usize, 0usize]; 3];
        for axis in 0..3 {
            let start = ((lo.to_array()[axis] - origin.to_array()[axis]) / brick_world)
                .floor()
                .max(0.0) as usize;
            let end = ((hi.to_array()[axis] - origin.to_array()[axis]) / brick_world)
                .floor()
                .max(0.0) as usize;
            ranges[axis] = [start.min(brick_dims[axis].saturating_sub(1)), end];
        }
        for z in ranges[2][0]..=ranges[2][1].min(brick_dims[2].saturating_sub(1)) {
            for y in ranges[1][0]..=ranges[1][1].min(brick_dims[1].saturating_sub(1)) {
                for x in ranges[0][0]..=ranges[0][1].min(brick_dims[0].saturating_sub(1)) {
                    marked[index(x, y, z)] = true;
                }
            }
        }
    }
    let mut out = Vec::new();
    for z in 0..brick_dims[2] {
        for y in 0..brick_dims[1] {
            for x in 0..brick_dims[0] {
                if marked[index(x, y, z)] {
                    out.push([x as i32, y as i32, z as i32]);
                }
            }
        }
    }
    out
}
