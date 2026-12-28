//! Impostor atlas baking: triangle mesh -> octahedral atlas.
//!
//! The atlas is a `cols x rows` grid of tiles; tile `(col, row)`
//! stores an orthographic render of the mesh seen from the
//! octahedral direction of the tile centre (the same mapping
//! [`crate::impostor::octa_decode`] / `grid_frame` use at
//! playback, so bake and selection can never disagree about which
//! tile a direction means).
//!
//! Baking is a software rasterisation: per atlas texel, cast the
//! orthographic ray for that texel through the triangle soup and
//! keep the nearest hit (albedo, interpolated normal, depth).
//! That is O(texels x triangles) — a bake-time cost, not a frame
//! cost — and it is exactly what `gpu/shaders/impostor_bake.glsl`
//! does per invocation on the GPU. The CPU rasteriser here is the
//! ground truth the GPU readback is checked against, and the
//! fallback for tiny meshes / headless importers.
//!
//! Depth is stored normalised over the mesh bounding sphere:
//! `0` at the nearest sphere surface facing the camera, `1` at
//! the far side; empty texels store depth `1` and alpha `0`.
//! Playback can use it for parallax offset; alpha is the coverage
//! mask. Lighting is *not* baked: albedo + normal are stored so
//! the impostor shades under the scene's lights like the mesh did
//! (the classic octahedral-impostor contract).

use crate::bake::BakeError;
use crate::impostor::octa_decode;

/// One triangle of the bake input: positions, per-corner normals
/// and a flat albedo. Per-corner colour is deliberately not
/// modelled — crowd impostors bake material albedo; textured
/// characters bake their texture into vertex colour first or use
/// the VAT tier.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BakeTriangle {
    pub positions: [[f32; 3]; 3],
    pub normals: [[f32; 3]; 3],
    pub albedo: [f32; 3],
}

/// Atlas geometry + mesh bounds, computed once.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImpostorBakePlan {
    pub cols: u32,
    pub rows: u32,
    /// Texels per tile edge (tiles are square).
    pub tile_size: u32,
    pub center: [f32; 3],
    /// Bounding-sphere radius; the orthographic frustum is the
    /// square `[-radius, radius]^2` around `center`.
    pub radius: f32,
}

impl ImpostorBakePlan {
    pub fn plan(
        triangles: &[BakeTriangle],
        cols: u32,
        rows: u32,
        tile_size: u32,
        max_texture_dim: u32,
    ) -> Result<Self, BakeError> {
        if triangles.is_empty() || cols == 0 || rows == 0 || tile_size == 0 {
            return Err(BakeError::Empty);
        }
        let width = cols.saturating_mul(tile_size);
        let height = rows.saturating_mul(tile_size);
        if width > max_texture_dim || height > max_texture_dim {
            return Err(BakeError::TextureTooLarge {
                width,
                height,
                cap: max_texture_dim,
            });
        }
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for (i, tri) in triangles.iter().enumerate() {
            for p in &tri.positions {
                for axis in 0..3 {
                    if !p[axis].is_finite() {
                        return Err(BakeError::NonFinite { index: i });
                    }
                    min[axis] = min[axis].min(p[axis]);
                    max[axis] = max[axis].max(p[axis]);
                }
            }
        }
        let center = [
            (min[0] + max[0]) * 0.5,
            (min[1] + max[1]) * 0.5,
            (min[2] + max[2]) * 0.5,
        ];
        let mut radius = 0.0f32;
        for tri in triangles {
            for p in &tri.positions {
                let d = dist(*p, center);
                radius = radius.max(d);
            }
        }
        if radius <= 1e-9 {
            return Err(BakeError::Empty);
        }
        Ok(Self {
            cols,
            rows,
            tile_size,
            center,
            radius,
        })
    }

    pub fn atlas_width(&self) -> u32 {
        self.cols * self.tile_size
    }

    pub fn atlas_height(&self) -> u32 {
        self.rows * self.tile_size
    }

    /// View direction for a tile: octahedral decode of the tile
    /// centre UV. The camera sits at `center + dir * radius`
    /// looking back at `center`, so a playback lookup for view
    /// direction `dir` (from object to camera) selects this tile.
    pub fn tile_direction(&self, col: u32, row: u32) -> [f32; 3] {
        octa_decode([
            (col as f32 + 0.5) / self.cols as f32,
            (row as f32 + 0.5) / self.rows as f32,
        ])
    }

    /// Orthonormal camera basis for a view direction: `forward`
    /// points from camera into the scene (`-dir`), `right`/`up`
    /// span the tile plane. The up reference flips near the poles
    /// so the basis never degenerates; the GPU shader uses the
    /// identical construction.
    pub fn tile_basis(&self, col: u32, row: u32) -> ([f32; 3], [f32; 3], [f32; 3]) {
        basis_for_direction(self.tile_direction(col, row))
    }

    /// Packed storage-buffer layout the GPU bake reads: 4 `vec4`
    /// per triangle — p0/albedo.r, p1/albedo.g, p2/albedo.b,
    /// face normal (computed here so the shader never re-derives
    /// it differently). Per-corner normals are averaged into the
    /// face normal for the GPU path; the CPU path interpolates
    /// corner normals. Both are documented, neither is hidden.
    pub fn pack_triangles(&self, triangles: &[BakeTriangle]) -> Vec<[f32; 4]> {
        let mut packed = Vec::with_capacity(triangles.len() * 4);
        for tri in triangles {
            for corner in 0..3 {
                packed.push([
                    tri.positions[corner][0],
                    tri.positions[corner][1],
                    tri.positions[corner][2],
                    tri.albedo[corner],
                ]);
            }
            let n = face_normal(tri);
            packed.push([n[0], n[1], n[2], 0.0]);
        }
        packed
    }

    /// CPU reference bake. Returns `(albedo_alpha, normal_depth)`
    /// texels, row-major over the whole atlas. Albedo texel:
    /// `rgb` albedo, `a` coverage (0/1). Normal texel: encoded
    /// normal in `rgb` (`n * 0.5 + 0.5`, world space), normalised
    /// depth in `a` (1 = empty/far).
    pub fn bake_cpu(&self, triangles: &[BakeTriangle]) -> (Vec<[f32; 4]>, Vec<[f32; 4]>) {
        let width = self.atlas_width() as usize;
        let height = self.atlas_height() as usize;
        let mut albedo = vec![[0.0, 0.0, 0.0, 0.0]; width * height];
        let mut normal_depth = vec![[0.5, 1.0, 0.5, 1.0]; width * height];
        for row in 0..self.rows {
            for col in 0..self.cols {
                let (right, up, forward) = self.tile_basis(col, row);
                for ty in 0..self.tile_size {
                    for tx in 0..self.tile_size {
                        // Texel centre in tile NDC, y up.
                        let nx = ((tx as f32 + 0.5) / self.tile_size as f32) * 2.0 - 1.0;
                        let ny = 1.0 - ((ty as f32 + 0.5) / self.tile_size as f32) * 2.0;
                        let origin = add(
                            add(self.center, scale(right, nx * self.radius)),
                            add(scale(up, ny * self.radius), scale(forward, -self.radius)),
                        );
                        if let Some(hit) = raycast_soup(triangles, origin, forward) {
                            let ax = (col * self.tile_size + tx) as usize;
                            let ay = (row * self.tile_size + ty) as usize;
                            let idx = ay * width + ax;
                            albedo[idx] = [hit.albedo[0], hit.albedo[1], hit.albedo[2], 1.0];
                            // t in [0, 2*radius] over the sphere.
                            let depth = (hit.t / (2.0 * self.radius)).clamp(0.0, 1.0);
                            normal_depth[idx] = [
                                hit.normal[0] * 0.5 + 0.5,
                                hit.normal[1] * 0.5 + 0.5,
                                hit.normal[2] * 0.5 + 0.5,
                                depth,
                            ];
                        }
                    }
                }
            }
        }
        (albedo, normal_depth)
    }
}

/// Camera basis for a view direction (object -> camera).
/// Returns `(right, up, forward)` with `forward = -dir`.
pub fn basis_for_direction(dir: [f32; 3]) -> ([f32; 3], [f32; 3], [f32; 3]) {
    let forward = scale(normalize(dir), -1.0);
    let reference = if forward[1].abs() > 0.99 {
        [0.0, 0.0, 1.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let right = normalize(cross(reference, forward));
    let up = cross(forward, right);
    (right, up, forward)
}

pub struct RayHit {
    pub t: f32,
    pub albedo: [f32; 3],
    pub normal: [f32; 3],
}

/// Nearest Möller–Trumbore hit against the soup, double-sided
/// (crowd meshes are not guaranteed closed; back faces still
/// cover the texel, with the normal flipped toward the camera).
pub fn raycast_soup(
    triangles: &[BakeTriangle],
    origin: [f32; 3],
    direction: [f32; 3],
) -> Option<RayHit> {
    let mut best: Option<RayHit> = None;
    for tri in triangles {
        let e1 = sub(tri.positions[1], tri.positions[0]);
        let e2 = sub(tri.positions[2], tri.positions[0]);
        let pvec = cross(direction, e2);
        let det = dot(e1, pvec);
        if det.abs() < 1e-12 {
            continue;
        }
        let inv_det = 1.0 / det;
        let tvec = sub(origin, tri.positions[0]);
        let u = dot(tvec, pvec) * inv_det;
        if !(0.0..=1.0).contains(&u) {
            continue;
        }
        let qvec = cross(tvec, e1);
        let v = dot(direction, qvec) * inv_det;
        if v < 0.0 || u + v > 1.0 {
            continue;
        }
        let t = dot(e2, qvec) * inv_det;
        if t < 0.0 {
            continue;
        }
        if best.as_ref().map(|b| t < b.t).unwrap_or(true) {
            let w = 1.0 - u - v;
            let mut normal = normalize([
                tri.normals[0][0] * w + tri.normals[1][0] * u + tri.normals[2][0] * v,
                tri.normals[0][1] * w + tri.normals[1][1] * u + tri.normals[2][1] * v,
                tri.normals[0][2] * w + tri.normals[1][2] * u + tri.normals[2][2] * v,
            ]);
            if dot(normal, direction) > 0.0 {
                normal = scale(normal, -1.0);
            }
            best = Some(RayHit {
                t,
                albedo: tri.albedo,
                normal,
            });
        }
    }
    best
}

fn face_normal(tri: &BakeTriangle) -> [f32; 3] {
    let sum = [
        tri.normals[0][0] + tri.normals[1][0] + tri.normals[2][0],
        tri.normals[0][1] + tri.normals[1][1] + tri.normals[2][1],
        tri.normals[0][2] + tri.normals[1][2] + tri.normals[2][2],
    ];
    if dot(sum, sum) > 1e-12 {
        normalize(sum)
    } else {
        normalize(cross(
            sub(tri.positions[1], tri.positions[0]),
            sub(tri.positions[2], tri.positions[0]),
        ))
    }
}

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn scale(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn normalize(a: [f32; 3]) -> [f32; 3] {
    let len = dot(a, a).sqrt();
    if len > 1e-12 {
        scale(a, 1.0 / len)
    } else {
        [0.0, 1.0, 0.0]
    }
}
fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    dot(sub(a, b), sub(a, b)).sqrt()
}
