//! GPU buffer layout contract for the Brixelizer / radiance
//! cascades compute port (`gpu/shaders/gi_voxelise.glsl`,
//! `gi_probe_classify.glsl`, `gi_cascade.glsl`,
//! `gi_cascade_sample.glsl`, executed by the RenderingDevice
//! harness in `gpu/tork_gpu_harness.gd`).
//!
//! This module is the single source of truth for the packed
//! layouts both sides share. Everything is `vec4`-granular
//! std430 storage buffers, so the GDScript harness can upload with
//! `PackedFloat32Array`/`PackedInt32Array` and no struct padding
//! surprises:
//!
//! - **Triangles** (`pack_triangles`): 8 vec4 per triangle —
//!   `p0/albedo.r, p1/albedo.g, p2/albedo.b, emissive/0,
//!   corner pseudo-normals n0/n1/n2 (w=0), face normal/0`.
//! - **Brick index**: one `i32` per brick in the dense brick grid
//!   (x fastest), `-1` for unallocated, else the brick's slot in
//!   the atlas.
//! - **Brick atlas**: per allocated brick, 512 voxels × 2 vec4 —
//!   `(sdf, albedo.rgb)` and `(emissive.rgb, 1)`. Voxel order
//!   matches `brick::voxel_index` (x fastest, then y, then z).
//! - **Brick list**: one `ivec4` per allocated brick
//!   `(coord.xyz, slot)` for the voxelisation dispatch, which
//!   runs one invocation per allocated voxel.
//! - **Cascade config**: one 10-vec4 block per level (see
//!   [`CascadeLevelPlan::config_vec4s`]), uploaded as a uniform
//!   buffer; the per-dispatch push constant is just
//!   `(level, reset_history, frame_index, 0)`.
//! - **Probes**: one vec4 per probe `(position.xyz, active)`.
//! - **Rays**: one vec4 per ray `(radiance.rgb, transmittance)` —
//!   the [`crate::RayInterval`] algebra in GPU form. Two ray
//!   buffers ping-pong by frame copy: the shader reads the
//!   previous frame's field for bounce feedback and temporal
//!   hysteresis, writes the current field, and the harness copies
//!   current → previous after the level dispatches.
//!
//! The plan math (level dims, spacing/octa doubling, interval
//! tiling, offsets) mirrors `cascade3` exactly; a test asserts the
//! GPU plan and the CPU solver agree on structure for the same
//! settings, so the port cannot drift from the reference.
//!
//! Honest scope: this module packs and plans; it does not dispatch.
//! Dispatch is the harness's job, SPIR-V compile is CI-verified,
//! and device dispatch proof is reported separately (see
//! `docs/gpu-wiring.md`). No GPU run is claimed here.

use crate::brick::{BrickGrid, BRICK_EDGE, BRICK_VOXELS};
use crate::cascade3::Cascade3Settings;
use crate::interval::MergeMode;
use crate::math::Vec3;
use crate::mesh::TriangleMesh;

/// vec4s per packed triangle.
pub const TRIANGLE_VEC4S: usize = 8;
/// Bytes per packed triangle.
pub const TRIANGLE_BYTES: usize = TRIANGLE_VEC4S * 16;
/// vec4s per atlas voxel: `(sdf, albedo)` + `(emissive, 1)`.
pub const VOXEL_VEC4S: usize = 2;
/// Bytes per atlas voxel.
pub const VOXEL_BYTES: usize = VOXEL_VEC4S * 16;
/// Bytes per probe / ray record.
pub const PROBE_BYTES: usize = 16;
pub const RAY_BYTES: usize = 16;
/// vec4s per cascade level config block.
pub const LEVEL_CONFIG_VEC4S: usize = 10;
/// Compute workgroup size for 1D GI dispatches (voxelise,
/// classify, cascade). The shaders declare the same.
pub const GI_WORKGROUP: u32 = 64;
/// Hard caps so a bad settings combination fails validation on
/// CPU instead of allocating gigabytes on GPU.
pub const MAX_CASCADE_LEVELS: usize = 6;
pub const MAX_TOTAL_RAYS: usize = 4_194_304;
pub const MAX_TOTAL_PROBES: usize = 1_048_576;
pub const MAX_BRICKS: usize = 65_536;

/// Pack a mesh into the GPU triangle buffer layout.
pub fn pack_triangles(mesh: &TriangleMesh) -> Vec<[f32; 4]> {
    let mut out = Vec::with_capacity(mesh.triangle_count() * TRIANGLE_VEC4S);
    for (index, tri) in mesh.triangles().iter().enumerate() {
        let corners = mesh.corner_pseudo_normals(index);
        let face = tri.face_normal();
        out.push([
            tri.positions[0].x,
            tri.positions[0].y,
            tri.positions[0].z,
            tri.albedo.x,
        ]);
        out.push([
            tri.positions[1].x,
            tri.positions[1].y,
            tri.positions[1].z,
            tri.albedo.y,
        ]);
        out.push([
            tri.positions[2].x,
            tri.positions[2].y,
            tri.positions[2].z,
            tri.albedo.z,
        ]);
        out.push([tri.emissive.x, tri.emissive.y, tri.emissive.z, 0.0]);
        for corner in corners {
            out.push([corner.x, corner.y, corner.z, 0.0]);
        }
        out.push([face.x, face.y, face.z, 0.0]);
    }
    out
}

/// Flatten vec4 records to little-endian bytes for upload.
pub fn vec4s_to_bytes(records: &[[f32; 4]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(records.len() * 16);
    for record in records {
        for component in record {
            out.extend_from_slice(&component.to_le_bytes());
        }
    }
    out
}

/// A brick grid packed for GPU upload (or produced by the GPU
/// voxelisation dispatch in the same layout).
#[derive(Clone, Debug, PartialEq)]
pub struct PackedBrickAtlas {
    pub origin: Vec3,
    pub voxel_size: f32,
    pub brick_dims: [usize; 3],
    pub narrow_band: f32,
    /// Dense brick grid → atlas slot, `-1` unallocated.
    pub brick_index: Vec<i32>,
    /// Allocated bricks in slot order: `(coord, slot)`.
    pub brick_list: Vec<[i32; 4]>,
    /// Atlas voxels: `allocated * 512 * 2` vec4 records.
    pub voxels: Vec<[f32; 4]>,
}

impl PackedBrickAtlas {
    pub fn allocated_bricks(&self) -> usize {
        self.brick_list.len()
    }

    pub fn index_bytes(&self) -> Vec<u8> {
        self.brick_index
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect()
    }

    pub fn list_bytes(&self) -> Vec<u8> {
        self.brick_list
            .iter()
            .flat_map(|record| record.iter().flat_map(|v| v.to_le_bytes()))
            .collect()
    }

    pub fn voxel_bytes(&self) -> Vec<u8> {
        vec4s_to_bytes(&self.voxels)
    }

    fn voxel_record(&self, vx: i32, vy: i32, vz: i32) -> Option<([f32; 4], [f32; 4])> {
        let e = BRICK_EDGE as i32;
        let (bx, by, bz) = (vx.div_euclid(e), vy.div_euclid(e), vz.div_euclid(e));
        if bx < 0
            || by < 0
            || bz < 0
            || bx as usize >= self.brick_dims[0]
            || by as usize >= self.brick_dims[1]
            || bz as usize >= self.brick_dims[2]
        {
            return None;
        }
        let slot = self.brick_index
            [(bz as usize * self.brick_dims[1] + by as usize) * self.brick_dims[0] + bx as usize];
        if slot < 0 {
            return None;
        }
        let local = ((vz.rem_euclid(e) as usize * BRICK_EDGE + vy.rem_euclid(e) as usize)
            * BRICK_EDGE
            + vx.rem_euclid(e) as usize)
            * VOXEL_VEC4S;
        let base = slot as usize * BRICK_VOXELS * VOXEL_VEC4S + local;
        Some((self.voxels[base], self.voxels[base + 1]))
    }

    /// CPU mirror of the shader's trilinear atlas sample, so tests
    /// can assert packed-atlas parity with `BrickGrid::sample_sdf`
    /// / `sample_material` without a GPU. Unallocated corners
    /// contribute the narrow band / white albedo, exactly as the
    /// CPU grid does.
    pub fn sample(&self, p: Vec3) -> (f32, Vec3, Vec3) {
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
        let mut sdf = [self.narrow_band; 8];
        let mut albedo = [Vec3::ONE; 8];
        let mut emissive = [Vec3::ZERO; 8];
        let mut n = 0;
        for dz in 0..2 {
            for dy in 0..2 {
                for dx in 0..2 {
                    if let Some((a, b)) =
                        self.voxel_record(base[0] + dx, base[1] + dy, base[2] + dz)
                    {
                        sdf[n] = a[0];
                        albedo[n] = Vec3::new(a[1], a[2], a[3]);
                        emissive[n] = Vec3::new(b[0], b[1], b[2]);
                    }
                    n += 1;
                }
            }
        }
        let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let tri = |c: [f32; 8]| {
            let x00 = lerp(c[0], c[1], frac[0]);
            let x10 = lerp(c[2], c[3], frac[0]);
            let x01 = lerp(c[4], c[5], frac[0]);
            let x11 = lerp(c[6], c[7], frac[0]);
            lerp(lerp(x00, x10, frac[1]), lerp(x01, x11, frac[1]), frac[2])
        };
        let tri3 = |c: [Vec3; 8]| {
            Vec3::new(
                tri(c.map(|v| v.x)),
                tri(c.map(|v| v.y)),
                tri(c.map(|v| v.z)),
            )
        };
        (tri(sdf), tri3(albedo), tri3(emissive))
    }
}

/// Pack a CPU-baked brick grid into the GPU atlas layout.
pub fn pack_brick_grid(grid: &BrickGrid) -> PackedBrickAtlas {
    let dims = grid.brick_dims();
    let mut brick_index = vec![-1i32; dims[0] * dims[1] * dims[2]];
    let mut brick_list = Vec::with_capacity(grid.allocated_bricks());
    let mut voxels = Vec::with_capacity(grid.allocated_bricks() * BRICK_VOXELS * VOXEL_VEC4S);
    for (slot, (coord, brick)) in grid.bricks().enumerate() {
        brick_index
            [(coord[2] as usize * dims[1] + coord[1] as usize) * dims[0] + coord[0] as usize] =
            slot as i32;
        brick_list.push([coord[0], coord[1], coord[2], slot as i32]);
        for i in 0..BRICK_VOXELS {
            voxels.push([
                brick.sdf[i],
                brick.albedo[i].x,
                brick.albedo[i].y,
                brick.albedo[i].z,
            ]);
            voxels.push([
                brick.emissive[i].x,
                brick.emissive[i].y,
                brick.emissive[i].z,
                1.0,
            ]);
        }
    }
    PackedBrickAtlas {
        origin: grid.origin(),
        voxel_size: grid.voxel_size(),
        brick_dims: dims,
        narrow_band: grid.narrow_band(),
        brick_index,
        brick_list,
        voxels,
    }
}

/// Empty atlas shell for GPU voxelisation: candidate bricks get
/// slots, voxels are zero-filled for the dispatch to write.
pub fn atlas_shell(
    origin: Vec3,
    voxel_size: f32,
    brick_dims: [usize; 3],
    narrow_band: f32,
    candidates: &[[i32; 3]],
) -> PackedBrickAtlas {
    let mut brick_index = vec![-1i32; brick_dims[0] * brick_dims[1] * brick_dims[2]];
    let mut brick_list = Vec::with_capacity(candidates.len());
    for (slot, coord) in candidates.iter().enumerate() {
        if coord[0] >= 0
            && coord[1] >= 0
            && coord[2] >= 0
            && (coord[0] as usize) < brick_dims[0]
            && (coord[1] as usize) < brick_dims[1]
            && (coord[2] as usize) < brick_dims[2]
        {
            brick_index[(coord[2] as usize * brick_dims[1] + coord[1] as usize) * brick_dims[0]
                + coord[0] as usize] = slot as i32;
            brick_list.push([coord[0], coord[1], coord[2], slot as i32]);
        }
    }
    PackedBrickAtlas {
        origin,
        voxel_size,
        brick_dims,
        narrow_band,
        brick_index,
        voxels: vec![[0.0; 4]; brick_list.len() * BRICK_VOXELS * VOXEL_VEC4S],
        brick_list,
    }
}

/// Why a GPU cascade plan was rejected.
#[derive(Clone, Debug, PartialEq)]
pub enum GpuPlanError {
    InvalidLevels { levels: usize },
    InvalidOctaRes { res: usize },
    InvalidSpacing { field: &'static str, value: f32 },
    InvalidBounds,
    TooManyRays { rays: usize, cap: usize },
    TooManyProbes { probes: usize, cap: usize },
    TooManyBricks { bricks: usize, cap: usize },
}

impl std::fmt::Display for GpuPlanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GpuPlanError::InvalidLevels { levels } => {
                write!(
                    f,
                    "cascade levels {levels} outside 1..={MAX_CASCADE_LEVELS}"
                )
            }
            GpuPlanError::InvalidOctaRes { res } => {
                write!(f, "base octahedral resolution {res} outside 2..=8")
            }
            GpuPlanError::InvalidSpacing { field, value } => {
                write!(f, "invalid {field}: {value}")
            }
            GpuPlanError::InvalidBounds => write!(f, "cascade bounds are empty or non-finite"),
            GpuPlanError::TooManyRays { rays, cap } => {
                write!(f, "cascade plan needs {rays} rays, cap is {cap}")
            }
            GpuPlanError::TooManyProbes { probes, cap } => {
                write!(f, "cascade plan needs {probes} probes, cap is {cap}")
            }
            GpuPlanError::TooManyBricks { bricks, cap } => {
                write!(f, "brick grid needs {bricks} bricks, cap is {cap}")
            }
        }
    }
}

impl std::error::Error for GpuPlanError {}

/// One cascade level's GPU plan: geometry, buffer offsets, and
/// dispatch size. Mirrors `Cascade3Level` structure.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CascadeLevelPlan {
    pub level: usize,
    pub dims: [usize; 3],
    pub spacing: f32,
    pub octa_res: usize,
    pub interval: (f32, f32),
    pub probe_offset: usize,
    pub ray_offset: usize,
}

impl CascadeLevelPlan {
    pub fn probe_count(&self) -> usize {
        self.dims[0] * self.dims[1] * self.dims[2]
    }
    pub fn directions(&self) -> usize {
        self.octa_res * self.octa_res
    }
    pub fn ray_count(&self) -> usize {
        self.probe_count() * self.directions()
    }
    /// 1D dispatch groups for the classify pass (one per probe).
    pub fn classify_groups(&self) -> u32 {
        (self.probe_count() as u32).div_ceil(GI_WORKGROUP)
    }
    /// 1D dispatch groups for the cascade pass (one per ray).
    pub fn cascade_groups(&self) -> u32 {
        (self.ray_count() as u32).div_ceil(GI_WORKGROUP)
    }
}

/// Full GPU cascade plan derived from the CPU solver settings plus
/// the brick atlas it traces against.
#[derive(Clone, Debug, PartialEq)]
pub struct GpuCascadePlan {
    pub settings: Cascade3Settings,
    pub brick_origin: Vec3,
    pub brick_voxel_size: f32,
    pub brick_dims: [usize; 3],
    pub narrow_band: f32,
    pub hysteresis: f32,
    /// Adaptive-hysteresis radiance-change scale (mirrors
    /// `TemporalSettings::change_scale`; <= 0 = fixed hysteresis).
    pub change_scale: f32,
    pub levels: Vec<CascadeLevelPlan>,
}

impl GpuCascadePlan {
    pub fn new(
        settings: Cascade3Settings,
        atlas: &PackedBrickAtlas,
        hysteresis: f32,
        change_scale: f32,
    ) -> Result<Self, GpuPlanError> {
        if settings.levels == 0 || settings.levels > MAX_CASCADE_LEVELS {
            return Err(GpuPlanError::InvalidLevels {
                levels: settings.levels,
            });
        }
        if !(2..=8).contains(&settings.base_octa_res) {
            return Err(GpuPlanError::InvalidOctaRes {
                res: settings.base_octa_res,
            });
        }
        for (field, value) in [
            ("base_spacing", settings.base_spacing),
            ("base_interval", settings.base_interval),
        ] {
            if !value.is_finite() || value <= 0.0 {
                return Err(GpuPlanError::InvalidSpacing { field, value });
            }
        }
        let size = settings.bounds_max - settings.bounds_min;
        if !(size.x > 0.0 && size.y > 0.0 && size.z > 0.0)
            || !size.x.is_finite()
            || !size.y.is_finite()
            || !size.z.is_finite()
        {
            return Err(GpuPlanError::InvalidBounds);
        }
        let total_bricks = atlas.brick_dims[0] * atlas.brick_dims[1] * atlas.brick_dims[2];
        if total_bricks > MAX_BRICKS || atlas.allocated_bricks() > MAX_BRICKS {
            return Err(GpuPlanError::TooManyBricks {
                bricks: total_bricks.max(atlas.allocated_bricks()),
                cap: MAX_BRICKS,
            });
        }

        let mut levels = Vec::with_capacity(settings.levels);
        let (mut probe_offset, mut ray_offset) = (0usize, 0usize);
        for level in 0..settings.levels {
            let scale = (1usize << level) as f32;
            let spacing = settings.base_spacing * scale;
            let octa_res = settings.base_octa_res << level;
            let dims = [
                ((size.x / spacing).floor() as usize + 1).max(1),
                ((size.y / spacing).floor() as usize + 1).max(1),
                ((size.z / spacing).floor() as usize + 1).max(1),
            ];
            let plan = CascadeLevelPlan {
                level,
                dims,
                spacing,
                octa_res,
                interval: settings.interval_of(level),
                probe_offset,
                ray_offset,
            };
            probe_offset += plan.probe_count();
            ray_offset += plan.ray_count();
            levels.push(plan);
        }
        if ray_offset > MAX_TOTAL_RAYS {
            return Err(GpuPlanError::TooManyRays {
                rays: ray_offset,
                cap: MAX_TOTAL_RAYS,
            });
        }
        if probe_offset > MAX_TOTAL_PROBES {
            return Err(GpuPlanError::TooManyProbes {
                probes: probe_offset,
                cap: MAX_TOTAL_PROBES,
            });
        }
        Ok(Self {
            settings,
            brick_origin: atlas.origin,
            brick_voxel_size: atlas.voxel_size,
            brick_dims: atlas.brick_dims,
            narrow_band: atlas.narrow_band,
            hysteresis: hysteresis.clamp(0.0, 0.98),
            change_scale,
            levels,
        })
    }

    pub fn total_probes(&self) -> usize {
        self.levels.iter().map(|l| l.probe_count()).sum()
    }
    pub fn total_rays(&self) -> usize {
        self.levels.iter().map(|l| l.ray_count()).sum()
    }
    pub fn probe_buffer_bytes(&self) -> usize {
        self.total_probes() * PROBE_BYTES
    }
    pub fn ray_buffer_bytes(&self) -> usize {
        self.total_rays() * RAY_BYTES
    }
    /// Level dispatch order: top-down, so each level merges an
    /// already-merged upper level (barrier between dispatches).
    pub fn dispatch_order(&self) -> Vec<usize> {
        (0..self.levels.len()).rev().collect()
    }

    /// Uniform-buffer config block for one level: 10 vec4s.
    ///
    /// ```text
    /// 0 bounds_min.xyz,        base_spacing
    /// 1 background.rgb,        base_interval
    /// 2 dims.xyz,              level
    /// 3 octa_res, probe_offset, ray_offset, upper_ray_offset (-1 top)
    /// 4 upper_dims.xyz,        upper_octa_res
    /// 5 t_min, t_max,          bounce_strength, normal_bias
    /// 6 hysteresis, merge_fix, relocate, max_trace_steps
    /// 7 brick_origin.xyz,      brick_voxel_size
    /// 8 brick_dims.xyz,        narrow_band
    /// 9 spacing, upper_spacing, hit_epsilon, change_scale
    /// ```
    /// Counts/offsets travel as floats (exact below 2^24, and the
    /// caps above keep them far below that) so the harness packs
    /// one `PackedFloat32Array`.
    pub fn level_config_vec4s(&self, level: usize) -> [[f32; 4]; LEVEL_CONFIG_VEC4S] {
        let plan = &self.levels[level];
        let upper = self.levels.get(level + 1);
        let normal_bias = if self.settings.normal_bias > 0.0 {
            self.settings.normal_bias
        } else {
            self.settings.base_spacing * 0.25
        };
        [
            [
                self.settings.bounds_min.x,
                self.settings.bounds_min.y,
                self.settings.bounds_min.z,
                self.settings.base_spacing,
            ],
            [
                self.settings.background.x,
                self.settings.background.y,
                self.settings.background.z,
                self.settings.base_interval,
            ],
            [
                plan.dims[0] as f32,
                plan.dims[1] as f32,
                plan.dims[2] as f32,
                level as f32,
            ],
            [
                plan.octa_res as f32,
                plan.probe_offset as f32,
                plan.ray_offset as f32,
                upper.map_or(-1.0, |u| u.ray_offset as f32),
            ],
            [
                upper.map_or(0.0, |u| u.dims[0] as f32),
                upper.map_or(0.0, |u| u.dims[1] as f32),
                upper.map_or(0.0, |u| u.dims[2] as f32),
                upper.map_or(0.0, |u| u.octa_res as f32),
            ],
            [
                plan.interval.0,
                plan.interval.1,
                self.settings.bounce_strength.clamp(0.0, 1.0),
                normal_bias,
            ],
            [
                self.hysteresis,
                if self.settings.merge_mode == MergeMode::TrilinearFix {
                    1.0
                } else {
                    0.0
                },
                if self.settings.relocate_probes {
                    1.0
                } else {
                    0.0
                },
                128.0,
            ],
            [
                self.brick_origin.x,
                self.brick_origin.y,
                self.brick_origin.z,
                self.brick_voxel_size,
            ],
            [
                self.brick_dims[0] as f32,
                self.brick_dims[1] as f32,
                self.brick_dims[2] as f32,
                self.narrow_band,
            ],
            [
                plan.spacing,
                upper.map_or(plan.spacing * 2.0, |u| u.spacing),
                self.brick_voxel_size * 0.5,
                self.change_scale,
            ],
        ]
    }

    /// All level configs concatenated for the uniform buffer.
    pub fn config_bytes(&self) -> Vec<u8> {
        let mut records = Vec::with_capacity(self.levels.len() * LEVEL_CONFIG_VEC4S);
        for level in 0..self.levels.len() {
            records.extend_from_slice(&self.level_config_vec4s(level));
        }
        vec4s_to_bytes(&records)
    }
}
