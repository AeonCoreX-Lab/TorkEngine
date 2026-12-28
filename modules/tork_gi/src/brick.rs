//! Sparse voxel SDF brick grid, Brixelizer-style: the world is cut
//! into 8x8x8-voxel bricks and only bricks near (or inside) geometry
//! are allocated. A brick whose voxels are all farther than the
//! narrow band from every occluder is skipped, so empty space costs
//! nothing and sampling it returns the band width — a conservative
//! lower bound on the true distance, which is exactly what sphere
//! tracing needs to stay safe.
//!
//! Own implementation from the published idea (sparse brick SDF for
//! ray-traced GI/AO, as in AMD's Brixelizer / FidelityFX Brixelizer
//! GI); no external code or SDK is used.

use crate::math::{lerp, lerp3, Vec3};
use crate::occluder::{scene_sdf, Occluder};
use std::collections::BTreeMap;

/// Voxels per brick edge.
pub const BRICK_EDGE: usize = 8;
/// Voxels per brick.
pub const BRICK_VOXELS: usize = BRICK_EDGE * BRICK_EDGE * BRICK_EDGE;

fn voxel_index(x: usize, y: usize, z: usize) -> usize {
    (z * BRICK_EDGE + y) * BRICK_EDGE + x
}

/// One 8^3 brick of baked SDF + material.
#[derive(Clone, Debug)]
pub struct Brick {
    pub sdf: Box<[f32; BRICK_VOXELS]>,
    pub albedo: Box<[Vec3; BRICK_VOXELS]>,
    pub emissive: Box<[Vec3; BRICK_VOXELS]>,
}

impl Brick {
    fn new() -> Self {
        Self {
            sdf: Box::new([f32::INFINITY; BRICK_VOXELS]),
            albedo: Box::new([Vec3::ONE; BRICK_VOXELS]),
            emissive: Box::new([Vec3::ZERO; BRICK_VOXELS]),
        }
    }
}

/// Sparse brick grid over an axis-aligned world region.
#[derive(Clone, Debug)]
pub struct BrickGrid {
    origin: Vec3,
    voxel_size: f32,
    /// Grid extent in bricks per axis.
    brick_dims: [usize; 3],
    /// Distances are stored accurately within this band of a surface;
    /// unallocated space reports exactly this value.
    narrow_band: f32,
    /// BTreeMap (not HashMap) so iteration order is deterministic.
    bricks: BTreeMap<[i32; 3], Brick>,
}

impl BrickGrid {
    /// Bake occluders into a sparse brick grid covering
    /// `origin .. origin + brick_dims * 8 * voxel_size`.
    ///
    /// `narrow_band` defaults sensibly at one brick diagonal when
    /// passed as `<= 0`.
    pub fn build(
        occluders: &[Occluder],
        origin: Vec3,
        voxel_size: f32,
        brick_dims: [usize; 3],
        narrow_band: f32,
    ) -> Self {
        Self::build_with_sampler(origin, voxel_size, brick_dims, narrow_band, |p| {
            let (d, idx) = scene_sdf(occluders, p);
            match idx {
                Some(idx) => (d, occluders[idx].albedo, occluders[idx].emissive),
                None => (d, Vec3::ONE, Vec3::ZERO),
            }
        })
    }

    /// Bake any signed-distance + material field into a sparse
    /// brick grid: the mesh voxeliser's entry point, and the seam
    /// where future fields (CSG, heightfields, imported SDFs) plug
    /// in without touching brick storage or tracing.
    ///
    /// The sampler returns `(signed_distance, albedo, emissive)` at
    /// a world point. It must be a true (or conservative lower
    /// bound) distance: the brick quick-reject and sphere tracing
    /// both rely on the 1-Lipschitz property. Bricks whose centre
    /// is farther than `narrow_band + half brick diagonal` from
    /// every surface are skipped, so empty space allocates nothing
    /// and samples as the narrow band.
    pub fn build_with_sampler<F>(
        origin: Vec3,
        voxel_size: f32,
        brick_dims: [usize; 3],
        narrow_band: f32,
        sampler: F,
    ) -> Self
    where
        F: Fn(Vec3) -> (f32, Vec3, Vec3),
    {
        let voxel_size = voxel_size.max(1e-6);
        let brick_world = voxel_size * BRICK_EDGE as f32;
        let narrow_band = if narrow_band > 0.0 {
            narrow_band
        } else {
            brick_world * 3.0f32.sqrt()
        };
        let mut grid = Self {
            origin,
            voxel_size,
            brick_dims,
            narrow_band,
            bricks: BTreeMap::new(),
        };

        for bz in 0..brick_dims[2] {
            for by in 0..brick_dims[1] {
                for bx in 0..brick_dims[0] {
                    // Quick reject: if the brick centre is farther than
                    // band + half diagonal from every surface, all its
                    // voxels are too (SDF is 1-Lipschitz).
                    let center = grid.brick_center(bx, by, bz);
                    let (center_d, _, _) = sampler(center);
                    if center_d > narrow_band + brick_world * 0.5 * 3.0f32.sqrt() {
                        continue;
                    }
                    let mut brick = Brick::new();
                    let mut any_near = false;
                    for vz in 0..BRICK_EDGE {
                        for vy in 0..BRICK_EDGE {
                            for vx in 0..BRICK_EDGE {
                                let p = grid.voxel_center(
                                    bx * BRICK_EDGE + vx,
                                    by * BRICK_EDGE + vy,
                                    bz * BRICK_EDGE + vz,
                                );
                                let (d, albedo, emissive) = sampler(p);
                                let i = voxel_index(vx, vy, vz);
                                brick.sdf[i] = d;
                                if d < narrow_band {
                                    any_near = true;
                                }
                                brick.albedo[i] = albedo;
                                brick.emissive[i] = emissive;
                            }
                        }
                    }
                    // Bricks fully inside geometry (all d << 0) are kept:
                    // `any_near` is true because d < narrow_band. Only
                    // far-outside bricks are dropped, which is what
                    // makes "missing brick => distance >= band" true.
                    if any_near {
                        grid.bricks.insert([bx as i32, by as i32, bz as i32], brick);
                    }
                }
            }
        }
        grid
    }

    pub fn origin(&self) -> Vec3 {
        self.origin
    }
    pub fn voxel_size(&self) -> f32 {
        self.voxel_size
    }
    pub fn brick_dims(&self) -> [usize; 3] {
        self.brick_dims
    }
    pub fn narrow_band(&self) -> f32 {
        self.narrow_band
    }
    pub fn allocated_bricks(&self) -> usize {
        self.bricks.len()
    }
    pub fn total_bricks(&self) -> usize {
        self.brick_dims[0] * self.brick_dims[1] * self.brick_dims[2]
    }
    /// Allocated brick at grid coordinate, if any.
    pub fn brick_at(&self, coord: [i32; 3]) -> Option<&Brick> {
        self.bricks.get(&coord)
    }
    /// Allocated bricks in deterministic (sorted coordinate) order:
    /// the order the GPU brick atlas packs them in.
    pub fn bricks(&self) -> impl Iterator<Item = ([i32; 3], &Brick)> {
        self.bricks.iter().map(|(coord, brick)| (*coord, brick))
    }
    /// World-space bounds of one brick.
    pub fn brick_bounds(&self, coord: [i32; 3]) -> (Vec3, Vec3) {
        let brick_world = self.voxel_size * BRICK_EDGE as f32;
        let min = self.origin
            + Vec3::new(coord[0] as f32, coord[1] as f32, coord[2] as f32) * brick_world;
        (min, min + Vec3::splat(brick_world))
    }
    /// Approximate heap bytes held by allocated bricks.
    pub fn memory_bytes(&self) -> usize {
        self.bricks.len() * BRICK_VOXELS * (4 + 12 + 12)
    }
    pub fn world_size(&self) -> Vec3 {
        Vec3::new(
            self.brick_dims[0] as f32,
            self.brick_dims[1] as f32,
            self.brick_dims[2] as f32,
        ) * (self.voxel_size * BRICK_EDGE as f32)
    }

    fn brick_center(&self, bx: usize, by: usize, bz: usize) -> Vec3 {
        self.origin
            + Vec3::new(bx as f32 + 0.5, by as f32 + 0.5, bz as f32 + 0.5)
                * (self.voxel_size * BRICK_EDGE as f32)
    }

    fn voxel_center(&self, vx: usize, vy: usize, vz: usize) -> Vec3 {
        self.origin + Vec3::new(vx as f32 + 0.5, vy as f32 + 0.5, vz as f32 + 0.5) * self.voxel_size
    }

    /// Raw stored voxel value, or `None` when its brick is unallocated
    /// (far outside geometry) or the voxel is outside the grid.
    fn voxel_sdf(&self, vx: i32, vy: i32, vz: i32) -> Option<f32> {
        let e = BRICK_EDGE as i32;
        let key = [vx.div_euclid(e), vy.div_euclid(e), vz.div_euclid(e)];
        let brick = self.bricks.get(&key)?;
        Some(
            brick.sdf[voxel_index(
                vx.rem_euclid(e) as usize,
                vy.rem_euclid(e) as usize,
                vz.rem_euclid(e) as usize,
            )],
        )
    }

    fn voxel_material(&self, vx: i32, vy: i32, vz: i32) -> Option<(Vec3, Vec3)> {
        let e = BRICK_EDGE as i32;
        let key = [vx.div_euclid(e), vy.div_euclid(e), vz.div_euclid(e)];
        let brick = self.bricks.get(&key)?;
        let i = voxel_index(
            vx.rem_euclid(e) as usize,
            vy.rem_euclid(e) as usize,
            vz.rem_euclid(e) as usize,
        );
        Some((brick.albedo[i], brick.emissive[i]))
    }

    /// Trilinear SDF sample. Unallocated corners contribute the
    /// narrow band (a conservative lower bound), so the result never
    /// overestimates the true distance by more than interpolation
    /// error inside allocated bricks. Points outside the grid report
    /// the band as well.
    pub fn sample_sdf(&self, p: Vec3) -> f32 {
        let (base, frac) = self.grid_coords(p);
        let mut corners = [0.0f32; 8];
        let mut n = 0;
        for dz in 0..2 {
            for dy in 0..2 {
                for dx in 0..2 {
                    corners[n] = self
                        .voxel_sdf(base[0] + dx, base[1] + dy, base[2] + dz)
                        .unwrap_or(self.narrow_band);
                    n += 1;
                }
            }
        }
        trilinear(corners, frac)
    }

    /// Trilinear (albedo, emissive) sample; unallocated space is
    /// white albedo, no emission.
    pub fn sample_material(&self, p: Vec3) -> (Vec3, Vec3) {
        let (base, frac) = self.grid_coords(p);
        let mut albedo = [Vec3::ONE; 8];
        let mut emissive = [Vec3::ZERO; 8];
        let mut n = 0;
        for dz in 0..2 {
            for dy in 0..2 {
                for dx in 0..2 {
                    if let Some((a, e)) =
                        self.voxel_material(base[0] + dx, base[1] + dy, base[2] + dz)
                    {
                        albedo[n] = a;
                        emissive[n] = e;
                    }
                    n += 1;
                }
            }
        }
        (trilinear3(albedo, frac), trilinear3(emissive, frac))
    }

    /// SDF gradient (surface normal estimate) by central differences.
    pub fn sample_normal(&self, p: Vec3) -> Vec3 {
        let e = self.voxel_size * 0.5;
        let dx = self.sample_sdf(p + Vec3::new(e, 0.0, 0.0))
            - self.sample_sdf(p - Vec3::new(e, 0.0, 0.0));
        let dy = self.sample_sdf(p + Vec3::new(0.0, e, 0.0))
            - self.sample_sdf(p - Vec3::new(0.0, e, 0.0));
        let dz = self.sample_sdf(p + Vec3::new(0.0, 0.0, e))
            - self.sample_sdf(p - Vec3::new(0.0, 0.0, e));
        Vec3::new(dx, dy, dz).normalized()
    }

    /// Continuous voxel coordinates: base voxel + fraction in [0,1).
    /// Voxel centres sit at integer+0.5 in grid space, hence the -0.5.
    fn grid_coords(&self, p: Vec3) -> ([i32; 3], [f32; 3]) {
        let g = (p - self.origin) * (1.0 / self.voxel_size);
        let c = [g.x - 0.5, g.y - 0.5, g.z - 0.5];
        let base = [
            c[0].floor() as i32,
            c[1].floor() as i32,
            c[2].floor() as i32,
        ];
        let frac = [
            c[0] - base[0] as f32,
            c[1] - base[1] as f32,
            c[2] - base[2] as f32,
        ];
        (base, frac)
    }
}

fn trilinear(c: [f32; 8], f: [f32; 3]) -> f32 {
    // Corner order: dx fastest, then dy, then dz.
    let x00 = lerp(c[0], c[1], f[0]);
    let x10 = lerp(c[2], c[3], f[0]);
    let x01 = lerp(c[4], c[5], f[0]);
    let x11 = lerp(c[6], c[7], f[0]);
    let y0 = lerp(x00, x10, f[1]);
    let y1 = lerp(x01, x11, f[1]);
    lerp(y0, y1, f[2])
}

fn trilinear3(c: [Vec3; 8], f: [f32; 3]) -> Vec3 {
    let x00 = lerp3(c[0], c[1], f[0]);
    let x10 = lerp3(c[2], c[3], f[0]);
    let x01 = lerp3(c[4], c[5], f[0]);
    let x11 = lerp3(c[6], c[7], f[0]);
    let y0 = lerp3(x00, x10, f[1]);
    let y1 = lerp3(x01, x11, f[1]);
    lerp3(y0, y1, f[2])
}
