//! GPU instancing + instance culling: the CPU reference for the
//! RenderingDevice compute chain in `gpu/tork_instancing_rd.gd`
//! (`instance_cull` -> `instance_scan` -> `instance_compact` ->
//! `instance_clear_tail`).
//!
//! One compute pass tests every instance (frustum AABB test +
//! Hi-Z occlusion against the depth pyramid), a prefix-sum scan
//! over per-workgroup visible counts assigns each survivor a
//! deterministic slot, and the compaction pass scatters
//! `VkDrawIndexedIndirectCommand`s + visible instance IDs into
//! dense buffers in input order — no CPU per-object submission,
//! and no atomic-append ordering nondeterminism, so the GPU
//! output must match this reference element for element.
//!
//! Buffer contract (std430, little-endian, shared verbatim with
//! the shaders and the GDScript packer):
//!
//! * [`GpuInstance`] — 64 bytes: AABB + flags, draw parameters,
//!   IDs. Uploaded once per scene change; per-frame movement
//!   re-uploads only dirty ranges ([`upload_ranges`], the same
//!   coalescing contract as `tork_bridge::upload`).
//! * [`CullParams::pack`] — 192-byte parameter block: view-proj
//!   matrix, six frustum planes, counts/mode, viewport + bias.
//! * Output: [`DrawIndexedIndirect`] commands (20 bytes each,
//!   `first_instance` = compacted slot), a `u32` visible-ID
//!   buffer indexed by that slot, a `u32` visible count, and a
//!   4×`u32` stats block. Slots at or past the visible count up
//!   to the instance count are zeroed by the clear-tail pass, so
//!   a draw may safely submit `instance_count` commands through
//!   Godot's `draw_list_draw_indirect` (which takes an explicit
//!   draw count, not a count buffer) without reading the count
//!   back on the CPU.
//!
//! Conservativeness: an instance is dropped only when it is
//! provably invisible — disabled, fully outside a frustum plane,
//! fully off-screen, or Hi-Z-occluded under the same rule as
//! [`crate::is_occluded`]. Non-finite bounds, boxes straddling
//! the near plane, and missing pyramids all keep the instance.

use crate::indirect::DrawIndexedIndirect;
use crate::projection::{is_occluded_capped, project_aabb, Aabb, Mat4, Projection, Vec3};
use crate::pyramid::DepthPyramid;

/// Instance is never drawn (parked / pooled slot).
pub const FLAG_DISABLED: u32 = 1 << 0;
/// Instance skips frustum + occlusion tests (sky, hero props).
pub const FLAG_NO_CULL: u32 = 1 << 1;
/// Instance is frustum-tested but never occlusion-culled
/// (transparents, effects that must not pop).
pub const FLAG_NO_OCCLUSION: u32 = 1 << 2;

/// Workgroup size of the cull/compact shaders; the scan pass
/// assigns one slot range per workgroup of this many instances.
pub const CULL_WORKGROUP: u32 = 256;

/// Hi-Z levels the cull shader binds (texture array slots).
/// Sampling caps at this many levels; the footprint scan widens
/// at the capped level, which stays conservative.
pub const MAX_SHADER_HIZ_LEVELS: u32 = 12;

/// One GPU instance record, 64 bytes, `repr(C)` so a CPU slice
/// uploads verbatim. Field groups are `vec4`-shaped for std430:
///
/// ```text
/// aabb_min.xyz, sphere_radius
/// aabb_max.xyz, flags (bit-cast u32)
/// draw:  index_count, first_index, vertex_offset (bits), instance_count
/// ids:   instance_id, mesh_id, material_id, transform_index
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(C)]
pub struct GpuInstance {
    pub aabb_min: [f32; 3],
    pub sphere_radius: f32,
    pub aabb_max: [f32; 3],
    pub flags: u32,
    pub draw: [u32; 4],
    pub ids: [u32; 4],
}

impl GpuInstance {
    pub const BYTES: usize = 64;

    /// Build from a world AABB and draw/ID parameters. The sphere
    /// radius is the AABB half-diagonal (centre is derivable).
    /// Inverted axes are swapped so the record is always a valid
    /// box; non-finite bounds are kept as-is and cull
    /// conservatively (never dropped) on both CPU and GPU.
    pub fn new(
        aabb: Aabb,
        flags: u32,
        index_count: u32,
        first_index: u32,
        vertex_offset: i32,
        instance_count: u32,
        ids: [u32; 4],
    ) -> GpuInstance {
        let min = [
            aabb.min.x.min(aabb.max.x),
            aabb.min.y.min(aabb.max.y),
            aabb.min.z.min(aabb.max.z),
        ];
        let max = [
            aabb.min.x.max(aabb.max.x),
            aabb.min.y.max(aabb.max.y),
            aabb.min.z.max(aabb.max.z),
        ];
        let half = [
            (max[0] - min[0]) * 0.5,
            (max[1] - min[1]) * 0.5,
            (max[2] - min[2]) * 0.5,
        ];
        let sphere_radius = (half[0] * half[0] + half[1] * half[1] + half[2] * half[2]).sqrt();
        GpuInstance {
            aabb_min: min,
            sphere_radius,
            aabb_max: max,
            flags,
            draw: [
                index_count,
                first_index,
                vertex_offset as u32,
                instance_count,
            ],
            ids,
        }
    }

    pub fn aabb(&self) -> Aabb {
        Aabb::new(
            Vec3::new(self.aabb_min[0], self.aabb_min[1], self.aabb_min[2]),
            Vec3::new(self.aabb_max[0], self.aabb_max[1], self.aabb_max[2]),
        )
    }

    pub fn center(&self) -> [f32; 3] {
        [
            (self.aabb_min[0] + self.aabb_max[0]) * 0.5,
            (self.aabb_min[1] + self.aabb_max[1]) * 0.5,
            (self.aabb_min[2] + self.aabb_max[2]) * 0.5,
        ]
    }

    pub fn is_disabled(&self) -> bool {
        self.flags & FLAG_DISABLED != 0
    }

    fn bounds_finite(&self) -> bool {
        self.aabb_min
            .iter()
            .chain(self.aabb_max.iter())
            .all(|v| v.is_finite())
    }

    /// Serialise to the 64-byte std430 record (little-endian).
    pub fn pack(&self, dst: &mut [u8]) {
        assert!(
            dst.len() >= Self::BYTES,
            "GpuInstance pack buffer too small"
        );
        let mut words = [0u32; 16];
        for i in 0..3 {
            words[i] = self.aabb_min[i].to_bits();
            words[4 + i] = self.aabb_max[i].to_bits();
        }
        words[3] = self.sphere_radius.to_bits();
        words[7] = self.flags;
        words[8..12].copy_from_slice(&self.draw);
        words[12..16].copy_from_slice(&self.ids);
        for (i, w) in words.iter().enumerate() {
            dst[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
        }
    }

    /// Inverse of [`GpuInstance::pack`]; `None` on a short slice.
    pub fn unpack(src: &[u8]) -> Option<GpuInstance> {
        if src.len() < Self::BYTES {
            return None;
        }
        let word = |i: usize| {
            u32::from_le_bytes([src[i * 4], src[i * 4 + 1], src[i * 4 + 2], src[i * 4 + 3]])
        };
        Some(GpuInstance {
            aabb_min: [
                f32::from_bits(word(0)),
                f32::from_bits(word(1)),
                f32::from_bits(word(2)),
            ],
            sphere_radius: f32::from_bits(word(3)),
            aabb_max: [
                f32::from_bits(word(4)),
                f32::from_bits(word(5)),
                f32::from_bits(word(6)),
            ],
            flags: word(7),
            draw: [word(8), word(9), word(10), word(11)],
            ids: [word(12), word(13), word(14), word(15)],
        })
    }
}

/// Pack a whole instance slice into one upload buffer.
pub fn pack_instances(instances: &[GpuInstance]) -> Vec<u8> {
    let mut out = vec![0u8; instances.len() * GpuInstance::BYTES];
    for (i, inst) in instances.iter().enumerate() {
        inst.pack(&mut out[i * GpuInstance::BYTES..(i + 1) * GpuInstance::BYTES]);
    }
    out
}

/// Dirty-range upload plan for the instance buffer: coalesce
/// changed instance indices into `(byte_offset, byte_len)` ranges
/// for `buffer_update`, merging ranges separated by at most
/// `gap_instances` unchanged instances (one larger upload beats
/// many small ones). Indices are sorted/deduped internally;
/// indices at or past `instance_count` are ignored. This is the
/// instance-unit form of the `tork_bridge::upload` contract.
pub fn upload_ranges(
    changed: &[u32],
    instance_count: u32,
    gap_instances: u32,
) -> Vec<(usize, usize)> {
    let mut idx: Vec<u32> = changed
        .iter()
        .copied()
        .filter(|&i| i < instance_count)
        .collect();
    idx.sort_unstable();
    idx.dedup();
    let mut ranges: Vec<(u32, u32)> = Vec::new(); // (first, end-exclusive) in instances
    for i in idx {
        match ranges.last_mut() {
            Some((_, end)) if i <= *end + gap_instances => {
                *end = (*end).max(i + 1);
            }
            _ => ranges.push((i, i + 1)),
        }
    }
    ranges
        .into_iter()
        .map(|(first, end)| {
            (
                first as usize * GpuInstance::BYTES,
                (end - first) as usize * GpuInstance::BYTES,
            )
        })
        .collect()
}

/// Six frustum planes, `normal . p + d >= 0` inside, extracted
/// from a view-projection matrix (Gribb–Hartmann) for Vulkan
/// clip space (`-w <= x,y <= w`, `0 <= z <= w`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrustumPlanes {
    /// Left, right, bottom, top, near, far; `(nx, ny, nz, d)`,
    /// normalised so `d` is a true distance.
    pub planes: [[f32; 4]; 6],
}

impl FrustumPlanes {
    pub fn from_view_proj(vp: &Mat4) -> FrustumPlanes {
        let m = &vp.m;
        // Row i of the column-major matrix.
        let row = |i: usize| [m[i], m[4 + i], m[8 + i], m[12 + i]];
        let (r0, r1, r2, r3) = (row(0), row(1), row(2), row(3));
        let add = |a: [f32; 4], b: [f32; 4]| [a[0] + b[0], a[1] + b[1], a[2] + b[2], a[3] + b[3]];
        let sub = |a: [f32; 4], b: [f32; 4]| [a[0] - b[0], a[1] - b[1], a[2] - b[2], a[3] - b[3]];
        let raw = [
            add(r3, r0), // left:   x >= -w
            sub(r3, r0), // right:  x <=  w
            add(r3, r1), // bottom: y >= -w
            sub(r3, r1), // top:    y <=  w
            r2,          // near:   z >= 0
            sub(r3, r2), // far:    z <=  w
        ];
        let mut planes = [[0.0f32; 4]; 6];
        for (dst, p) in planes.iter_mut().zip(raw.iter()) {
            let len = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
            if len.is_finite() && len > 1e-12 {
                *dst = [p[0] / len, p[1] / len, p[2] / len, p[3] / len];
            } else {
                // Degenerate plane: contains everything, so a bad
                // matrix culls nothing instead of everything.
                *dst = [0.0, 0.0, 0.0, f32::INFINITY];
            }
        }
        FrustumPlanes { planes }
    }

    /// Conservative AABB test via the p-vertex (the corner most
    /// aligned with each plane normal). Non-finite bounds are
    /// reported visible.
    pub fn aabb_visible(&self, min: [f32; 3], max: [f32; 3]) -> bool {
        if !min.iter().chain(max.iter()).all(|v| v.is_finite()) {
            return true;
        }
        for p in &self.planes {
            let px = if p[0] >= 0.0 { max[0] } else { min[0] };
            let py = if p[1] >= 0.0 { max[1] } else { min[1] };
            let pz = if p[2] >= 0.0 { max[2] } else { min[2] };
            if p[0] * px + p[1] * py + p[2] * pz + p[3] < 0.0 {
                return false;
            }
        }
        true
    }

    pub fn sphere_visible(&self, center: [f32; 3], radius: f32) -> bool {
        if !center.iter().all(|v| v.is_finite()) || !radius.is_finite() {
            return true;
        }
        self.planes
            .iter()
            .all(|p| p[0] * center[0] + p[1] * center[1] + p[2] * center[2] + p[3] >= -radius)
    }
}

/// How much culling the GPU pass performs. Tier gating picks the
/// mode + budget; the shader receives it as a uniform so switching
/// tiers never recompiles a pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CullMode {
    /// Everything enabled is drawn (debug / tiny scenes).
    Off = 0,
    /// Frustum only (no pyramid, or pyramid one frame stale).
    FrustumOnly = 1,
    /// Frustum + Hi-Z occlusion (the production path).
    FrustumAndHiz = 2,
}

impl CullMode {
    pub fn from_u32(v: u32) -> CullMode {
        match v {
            0 => CullMode::Off,
            1 => CullMode::FrustumOnly,
            _ => CullMode::FrustumAndHiz,
        }
    }
}

/// Per-tier instancing budget. Caps mirror the harness tiers
/// (`apply_tier`: mobile builds 4 Hi-Z levels, balanced 6,
/// all-on the full pyramid); instance caps bound the scan pass
/// (one workgroup of offsets per 256 instances, single-workgroup
/// scan) and worst-case buffer sizes on phone GPUs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CullBudget {
    pub max_instances: u32,
    pub max_hiz_levels: u32,
    pub mode: CullMode,
}

impl CullBudget {
    pub const MOBILE: CullBudget = CullBudget {
        max_instances: 65_536,
        max_hiz_levels: 4,
        mode: CullMode::FrustumAndHiz,
    };
    pub const BALANCED: CullBudget = CullBudget {
        max_instances: 262_144,
        max_hiz_levels: 6,
        mode: CullMode::FrustumAndHiz,
    };
    pub const DESKTOP: CullBudget = CullBudget {
        max_instances: 1_048_576,
        max_hiz_levels: 99,
        mode: CullMode::FrustumAndHiz,
    };

    /// Harness tier names (`mobile` / `balanced` / anything else
    /// is the all-on desktop tier, matching `apply_tier`).
    pub fn for_tier_name(name: &str) -> CullBudget {
        match name {
            "mobile" | "low" => CullBudget::MOBILE,
            "balanced" | "medium" => CullBudget::BALANCED,
            _ => CullBudget::DESKTOP,
        }
    }

    /// Workgroups for the cull/compact dispatches at `count`.
    pub fn workgroups(count: u32) -> u32 {
        count.div_ceil(CULL_WORKGROUP).max(1)
    }
}

/// Everything one cull dispatch needs. [`CullParams::pack`]
/// serialises the exact 192-byte block the shaders read.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CullParams {
    pub view_proj: Mat4,
    pub viewport: (u32, u32),
    /// Occlusion bias against self-occlusion acne (depth units).
    pub bias: f32,
    pub mode: CullMode,
    /// Instances past this cap are not tested or drawn; they are
    /// counted as overflow so a truncated scene is loud, not
    /// silently missing geometry.
    pub max_instances: u32,
    /// Coarsest Hi-Z level the test may sample (tier cap).
    pub max_hiz_level: u32,
}

impl CullParams {
    pub const PACKED_BYTES: usize = 192;

    pub fn new(view_proj: Mat4, viewport: (u32, u32), budget: CullBudget) -> CullParams {
        CullParams {
            view_proj,
            viewport,
            bias: 0.0,
            mode: budget.mode,
            max_instances: budget.max_instances,
            max_hiz_level: budget.max_hiz_levels.saturating_sub(1),
        }
    }

    /// std430 layout: `mat4 view_proj; vec4 planes[6];
    /// uvec4 counts (instance_count, mode, max_hiz_level, _);
    /// vec4 misc (viewport_w, viewport_h, bias, _)`.
    /// `instance_count` is the dispatch count (already capped).
    pub fn pack(&self, instance_count: u32) -> [u8; Self::PACKED_BYTES] {
        let mut out = [0u8; Self::PACKED_BYTES];
        fn put_f32(out: &mut [u8], offset: usize, v: f32) {
            out[offset..offset + 4].copy_from_slice(&v.to_le_bytes());
        }
        for (i, v) in self.view_proj.m.iter().enumerate() {
            put_f32(&mut out, i * 4, *v);
        }
        let frustum = FrustumPlanes::from_view_proj(&self.view_proj);
        for (p, plane) in frustum.planes.iter().enumerate() {
            for (c, v) in plane.iter().enumerate() {
                put_f32(&mut out, 64 + p * 16 + c * 4, *v);
            }
        }
        let counts = [instance_count, self.mode as u32, self.max_hiz_level, 0];
        for (i, v) in counts.iter().enumerate() {
            out[160 + i * 4..164 + i * 4].copy_from_slice(&v.to_le_bytes());
        }
        put_f32(&mut out, 176, self.viewport.0 as f32);
        put_f32(&mut out, 180, self.viewport.1 as f32);
        put_f32(
            &mut out,
            184,
            if self.bias.is_finite() {
                self.bias.max(0.0)
            } else {
                0.0
            },
        );
        out
    }
}

/// Why instances were dropped; mirrors the GPU stats buffer
/// (`visible, frustum_culled, hiz_culled, disabled`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CullStats {
    pub total: u32,
    pub visible: u32,
    pub frustum_culled: u32,
    pub hiz_culled: u32,
    pub disabled: u32,
    /// Instances past `max_instances`: untested, undrawn.
    pub overflow: u32,
}

/// CPU-reference cull output: the exact buffers the GPU chain
/// produces, in input order.
#[derive(Debug, Clone, PartialEq)]
pub struct CullOutput {
    /// Instance IDs (`ids[0]`) of survivors, input order.
    pub visible_ids: Vec<u32>,
    /// One indirect command per survivor; `first_instance` is
    /// the survivor's slot in `visible_ids`.
    pub commands: Vec<DrawIndexedIndirect>,
    pub stats: CullStats,
}

/// The ground-truth cull. `pyramid` is the previous frame's
/// Hi-Z pyramid in a real renderer (one frame of latency;
/// disocclusion is covered by the conservative bias + re-test).
/// Passing `None`, or `CullMode::FrustumOnly`, skips occlusion.
pub fn cull_instances(
    instances: &[GpuInstance],
    params: &CullParams,
    pyramid: Option<&DepthPyramid>,
) -> CullOutput {
    let frustum = FrustumPlanes::from_view_proj(&params.view_proj);
    let tested = (instances.len() as u32).min(params.max_instances) as usize;
    let mut stats = CullStats {
        total: instances.len() as u32,
        overflow: instances.len() as u32 - tested as u32,
        ..Default::default()
    };
    let mut visible_ids = Vec::new();
    let mut commands = Vec::new();
    for inst in &instances[..tested] {
        if inst.is_disabled() {
            stats.disabled += 1;
            continue;
        }
        let visible = if params.mode == CullMode::Off
            || inst.flags & FLAG_NO_CULL != 0
            || !inst.bounds_finite()
        {
            true
        } else if !frustum.aabb_visible(inst.aabb_min, inst.aabb_max) {
            stats.frustum_culled += 1;
            false
        } else {
            match project_aabb(&inst.aabb(), &params.view_proj, params.viewport) {
                Projection::BehindCamera => true,
                Projection::OffScreen => {
                    stats.frustum_culled += 1;
                    false
                }
                Projection::Rect(rect) => {
                    let occluded = params.mode == CullMode::FrustumAndHiz
                        && inst.flags & FLAG_NO_OCCLUSION == 0
                        && pyramid.is_some_and(|pyr| {
                            is_occluded_capped(pyr, &rect, params.bias, params.max_hiz_level)
                        });
                    if occluded {
                        stats.hiz_culled += 1;
                    }
                    !occluded
                }
            }
        };
        if visible {
            let slot = visible_ids.len() as u32;
            visible_ids.push(inst.ids[0]);
            commands.push(DrawIndexedIndirect {
                index_count: inst.draw[0],
                instance_count: inst.draw[3],
                first_index: inst.draw[1],
                vertex_offset: inst.draw[2] as i32,
                first_instance: slot,
            });
        }
    }
    stats.visible = visible_ids.len() as u32;
    CullOutput {
        visible_ids,
        commands,
        stats,
    }
}
