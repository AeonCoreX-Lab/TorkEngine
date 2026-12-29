//! Unified GPU data contract for the particle system.
//!
//! One layout, consumed by both sides:
//!
//! - three vec4 SoA storage buffers (bindings 0/1/2, 16-byte
//!   stride: position+size, velocity+age, lifetime/alpha/seed/
//!   pad) — the CPU `ParticleSystem` arrays packed by
//!   `pack_buffer` / `pack_all`, and the exact buffers
//!   `gpu/shaders/particle_integrate.glsl` integrates in place;
//! - the foliage bend field (binding 3, owned by `tork_foliage`,
//!   read-only here);
//! - analytic colliders (binding 4, 48-byte records packed by
//!   `pack_colliders`);
//! - a 208-byte uniform block (binding 5, thirteen vec4s packed
//!   by `pack_uniforms`) mirroring emitter + forces + lifetime
//!   curves + step parameters.
//!
//! Push constants carry only the bend-grid geometry and the
//! collider count (`pack_push_constants`, 24 bytes); everything
//! else lives in the uniform block so the CPU reference step
//! (`gpu_step::step_packed`) and the shader read identical
//! parameters. There is no second interleaved layout any more.

use crate::collision::{Collider, ColliderShape, CollisionResponse};
use crate::particle::{Curve, Emitter, Forces, ParticleSystem};

/// Maximum analytic colliders the GPU step resolves per particle.
/// The CPU system accepts any count; packing more than this is an
/// error, never a silent truncation.
pub const MAX_GPU_COLLIDERS: usize = 16;

/// Uniform block size in bytes (thirteen vec4s).
pub const UNIFORM_BYTES: usize = 208;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BufferKind {
    /// vec4: position xyz, size. Binding 0.
    PositionSize,
    /// vec4: velocity xyz, age. Binding 1.
    VelocityAge,
    /// vec4: lifetime, alpha, per-particle seed, pad (0). Binding 2.
    Meta,
    /// vec4 per foliage cell: displacement xz, velocity xz.
    /// Binding 3, owned by the foliage pass.
    BendCells,
    /// Three vec4s per collider (see `pack_colliders`). Binding 4.
    Colliders,
}

impl BufferKind {
    pub fn binding(&self) -> u32 {
        match self {
            BufferKind::PositionSize => 0,
            BufferKind::VelocityAge => 1,
            BufferKind::Meta => 2,
            BufferKind::BendCells => 3,
            BufferKind::Colliders => 4,
        }
    }
    pub fn stride_bytes(&self) -> u32 {
        match self {
            BufferKind::Colliders => 48,
            _ => 16,
        }
    }
    /// The three SoA buffers `pack_all` stages, in binding order.
    pub fn soa_kinds() -> [BufferKind; 3] {
        [
            BufferKind::PositionSize,
            BufferKind::VelocityAge,
            BufferKind::Meta,
        ]
    }
}

#[derive(Clone, Copy, Debug)]
pub struct BufferDesc {
    pub kind: BufferKind,
    pub binding: u32,
    pub stride_bytes: u32,
    pub element_count: usize,
}

impl BufferDesc {
    pub fn total_bytes(&self) -> usize {
        self.stride_bytes as usize * self.element_count
    }
}

#[derive(Clone, Debug)]
pub struct ComputeDescriptor {
    pub capacity: usize,
    pub max_colliders: usize,
    pub workgroup_size: u32,
    pub buffers: Vec<BufferDesc>,
    /// Uniform block mirroring Emitter + Forces + curves; layout
    /// in `uniform_layout`, bytes from `pack_uniforms`.
    pub uniform_bytes: usize,
}

impl ComputeDescriptor {
    pub fn for_system(capacity: usize, _emitter: &Emitter, _forces: &Forces) -> Self {
        Self::with_colliders(capacity, MAX_GPU_COLLIDERS)
    }

    pub fn with_colliders(capacity: usize, max_colliders: usize) -> Self {
        let buffer = |kind: BufferKind, element_count: usize| BufferDesc {
            kind,
            binding: kind.binding(),
            stride_bytes: kind.stride_bytes(),
            element_count,
        };
        Self {
            capacity,
            max_colliders,
            workgroup_size: 64,
            buffers: vec![
                buffer(BufferKind::PositionSize, capacity),
                buffer(BufferKind::VelocityAge, capacity),
                buffer(BufferKind::Meta, capacity),
                buffer(BufferKind::Colliders, max_colliders),
            ],
            uniform_bytes: UNIFORM_BYTES,
        }
    }

    pub fn dispatch_groups(&self) -> u32 {
        (self.capacity as u32).div_ceil(self.workgroup_size)
    }

    /// Bytes for every buffer in `buffers` (SoA + colliders; the
    /// bend field is foliage-owned and not counted).
    pub fn total_buffer_bytes(&self) -> usize {
        self.buffers.iter().map(|b| b.total_bytes()).sum()
    }

    /// Bytes of the three-region `pack_all` staging buffer.
    pub fn staging_buffer_bytes(&self) -> usize {
        3 * self.capacity * 16
    }

    /// Byte offset of an SoA buffer's region inside a `pack_all`
    /// staging buffer (regions are capacity-sized, in binding
    /// order). Colliders/bend are not part of staging.
    pub fn staging_offset(&self, kind: BufferKind) -> usize {
        kind.binding() as usize * self.capacity * 16
    }

    /// Human-readable uniform layout for the shader author.
    /// Must match `pack_uniforms` and the GLSL block exactly
    /// (tested by offsets).
    pub fn uniform_layout(&self) -> &'static str {
        "vec4 emitter_pos_rate; vec4 emitter_dir_speed; vec4 gravity_drag; \
         vec4 wind_curl_strength; vec4 attractor_pos_strength; \
         vec4 lifetime_jitter_size_spread; vec4 dt_time_seed_capacity; \
         vec4 curl_scale_attractor_on_seed_lo_seed_hi; \
         vec4 size_curve_t; vec4 size_curve_v; \
         vec4 alpha_curve_t; vec4 alpha_curve_v; \
         vec4 collision_radius_scale_collider_count_respawn_sway;"
    }
}

fn write_f32(out: &mut [u8], byte_offset: usize, value: f32) {
    out[byte_offset..byte_offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn write_vec4(out: &mut [u8], slot: usize, value: [f32; 4]) {
    for (k, component) in value.iter().enumerate() {
        write_f32(out, slot * 16 + k * 4, *component);
    }
}

/// Visit (slot, particle_index) pairs: `order` if given (a
/// permutation of `0..alive`, e.g. from `sorted_indices`), else
/// identity. Out-of-range indices in `order` are skipped
/// (their slot is left untouched) rather than panicking.
fn for_each_slot(
    alive: usize,
    order: Option<&[u32]>,
    slots_available: usize,
    mut f: impl FnMut(usize, usize),
) {
    match order {
        Some(order) => {
            for (slot, &index) in order.iter().enumerate() {
                if slot >= slots_available {
                    break;
                }
                if (index as usize) < alive {
                    f(slot, index as usize);
                }
            }
        }
        None => {
            for slot in 0..alive.min(slots_available) {
                f(slot, slot);
            }
        }
    }
}

/// Pack one SoA buffer's vec4s into `out` (little-endian f32).
/// Returns particles written: at most `alive` and at most
/// `out.len() / 16`. Non-SoA kinds write nothing.
pub fn pack_buffer(
    kind: BufferKind,
    system: &ParticleSystem,
    order: Option<&[u32]>,
    out: &mut [u8],
) -> usize {
    if !BufferKind::soa_kinds().contains(&kind) {
        return 0;
    }
    let slots = out.len() / 16;
    let mut written = 0;
    for_each_slot(system.alive(), order, slots, |slot, i| {
        let value = match kind {
            BufferKind::PositionSize => [
                system.pos[i][0],
                system.pos[i][1],
                system.pos[i][2],
                system.size[i],
            ],
            BufferKind::VelocityAge => [
                system.vel[i][0],
                system.vel[i][1],
                system.vel[i][2],
                system.age[i],
            ],
            _ => [system.lifetime[i], system.alpha[i], system.seed[i], 0.0],
        };
        write_vec4(out, slot, value);
        written += 1;
    });
    written
}

/// Pack all three SoA buffers into one staging buffer with
/// capacity-sized regions in binding order (see
/// `ComputeDescriptor::staging_offset`); `out` should be
/// `descriptor.staging_buffer_bytes()` long. Only the alive
/// prefix of each region is written. Returns particles packed.
pub fn pack_all(
    descriptor: &ComputeDescriptor,
    system: &ParticleSystem,
    order: Option<&[u32]>,
    out: &mut [u8],
) -> usize {
    let mut written = 0;
    for kind in BufferKind::soa_kinds() {
        let offset = descriptor.staging_offset(kind);
        let region_len = descriptor.capacity * 16;
        if offset >= out.len() {
            break;
        }
        let end = (offset + region_len).min(out.len());
        written = pack_buffer(kind, system, order, &mut out[offset..end]);
    }
    written
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackError {
    /// More colliders than `MAX_GPU_COLLIDERS`.
    TooManyColliders,
    /// Output slice smaller than the records need.
    OutputTooSmall,
    /// Non-finite value in a collider (would poison the shader).
    NonFinite,
}

/// Pack analytic colliders into 48-byte records (binding 4):
///
/// ```text
/// vec4 a: kind (0 plane, 1 sphere, 2 sphere container),
///         response (0 bounce, 1 stick, 2 kill),
///         restitution, friction
/// vec4 b: plane normal xyz + offset, or sphere centre xyz + radius
/// vec4 c: rest_speed, 0, 0, 0
/// ```
///
/// Kind/response travel as exact f32 integers so one std430
/// float buffer describes everything; the shader and
/// `gpu_step` decode the same record. Returns records written.
pub fn pack_colliders(colliders: &[Collider], out: &mut [u8]) -> Result<usize, PackError> {
    if colliders.len() > MAX_GPU_COLLIDERS {
        return Err(PackError::TooManyColliders);
    }
    if out.len() < colliders.len() * 48 {
        return Err(PackError::OutputTooSmall);
    }
    for (slot, collider) in colliders.iter().enumerate() {
        let (kind, shape) = match collider.shape {
            ColliderShape::Plane { normal, offset } => {
                (0.0, [normal[0], normal[1], normal[2], offset])
            }
            ColliderShape::Sphere {
                center,
                radius,
                inside,
            } => (
                if inside { 2.0 } else { 1.0 },
                [center[0], center[1], center[2], radius],
            ),
        };
        let (response, restitution, friction, rest_speed) = match collider.response {
            CollisionResponse::Bounce {
                restitution,
                friction,
                rest_speed,
            } => (0.0, restitution, friction, rest_speed),
            CollisionResponse::Stick => (1.0, 0.0, 0.0, 0.0),
            CollisionResponse::Kill => (2.0, 0.0, 0.0, 0.0),
        };
        let record = [
            [kind, response, restitution, friction],
            shape,
            [rest_speed, 0.0, 0.0, 0.0],
        ];
        if record.iter().flatten().any(|v| !v.is_finite()) {
            return Err(PackError::NonFinite);
        }
        for (k, vec4) in record.iter().enumerate() {
            write_vec4(&mut out[slot * 48..slot * 48 + 48], k, *vec4);
        }
    }
    Ok(colliders.len())
}

/// Step parameters that are not part of `Emitter`/`Forces`.
#[derive(Clone, Copy, Debug)]
pub struct UniformParams {
    pub dt: f32,
    pub time: f32,
    pub seed: u64,
    pub capacity: usize,
    pub size_curve: Curve,
    pub alpha_curve: Curve,
    pub collision_radius_scale: f32,
    pub collider_count: usize,
    /// Dead pool slots respawn from the emitter (GPU pool mode).
    /// Off = dead stays dead (CPU-parity mode).
    pub respawn: bool,
    /// Foliage bend-field sway acceleration scale.
    pub sway: f32,
}

/// Pack the 208-byte uniform block (thirteen vec4s, layout in
/// `ComputeDescriptor::uniform_layout`). The seed travels as two
/// exact 16-bit halves in `misc.zw` (f32 integers are exact to
/// 2^24, so a full u32 seed cannot ride in one float);
/// `dt_time_seed_capacity.z` keeps the low 24 bits for respawn
/// hashing convenience. The attractor vec4 is zeroed and its
/// flag cleared when disabled.
pub fn pack_uniforms(
    emitter: &Emitter,
    forces: &Forces,
    params: &UniformParams,
) -> [u8; UNIFORM_BYTES] {
    let mut out = [0u8; UNIFORM_BYTES];
    let (attractor_pos, attractor_strength, attractor_on) = match forces.attractor {
        Some((pos, strength)) => (pos, strength, 1.0),
        None => ([0.0; 3], 0.0, 0.0),
    };
    let seed32 = (params.seed as u32) ^ ((params.seed >> 32) as u32);
    let curve_t = |c: &Curve| [c.keys[0].0, c.keys[1].0, c.keys[2].0, c.keys[3].0];
    let curve_v = |c: &Curve| [c.keys[0].1, c.keys[1].1, c.keys[2].1, c.keys[3].1];
    let vec4s: [[f32; 4]; 13] = [
        [
            emitter.pos[0],
            emitter.pos[1],
            emitter.pos[2],
            emitter.rate_per_second,
        ],
        [
            emitter.direction[0],
            emitter.direction[1],
            emitter.direction[2],
            emitter.speed,
        ],
        [
            forces.gravity[0],
            forces.gravity[1],
            forces.gravity[2],
            forces.drag,
        ],
        [
            forces.wind[0],
            forces.wind[1],
            forces.wind[2],
            forces.curl_strength,
        ],
        [
            attractor_pos[0],
            attractor_pos[1],
            attractor_pos[2],
            attractor_strength,
        ],
        [
            emitter.lifetime,
            emitter.lifetime_jitter,
            emitter.start_size,
            emitter.spread,
        ],
        [
            params.dt,
            params.time,
            (seed32 & 0x00FF_FFFF) as f32,
            params.capacity as f32,
        ],
        [
            forces.curl_scale,
            attractor_on,
            (seed32 & 0xFFFF) as f32,
            (seed32 >> 16) as f32,
        ],
        curve_t(&params.size_curve),
        curve_v(&params.size_curve),
        curve_t(&params.alpha_curve),
        curve_v(&params.alpha_curve),
        [
            params.collision_radius_scale,
            params.collider_count as f32,
            if params.respawn { 1.0 } else { 0.0 },
            params.sway,
        ],
    ];
    for (slot, value) in vec4s.iter().enumerate() {
        write_vec4(&mut out, slot, *value);
    }
    out
}

/// Push-constant block (24 bytes, six f32): bend-grid width,
/// height, origin x, origin z, cell size, collider count. The
/// count duplicates the uniform value so a dispatch can shrink
/// the collider list without rewriting the uniform buffer; the
/// shader reads the push value.
pub fn pack_push_constants(
    bend_grid: [u32; 2],
    bend_origin: [f32; 2],
    bend_cell_size: f32,
    collider_count: usize,
) -> [u8; 24] {
    let values = [
        bend_grid[0] as f32,
        bend_grid[1] as f32,
        bend_origin[0],
        bend_origin[1],
        bend_cell_size,
        collider_count as f32,
    ];
    let mut out = [0u8; 24];
    for (i, value) in values.iter().enumerate() {
        write_f32(&mut out, i * 4, *value);
    }
    out
}
