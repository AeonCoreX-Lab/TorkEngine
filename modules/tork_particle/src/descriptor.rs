//! Buffer packing contract for the CPU particle system.
//!
//! Three vec4 SoA buffers (bindings 0/1/2, 16-byte stride) plus
//! a 128-byte uniform block, with packers that write exact
//! little-endian `f32` bytes. Packing can follow a sorted index
//! order (see `sort`) so the uploaded buffer is already
//! back-to-front for alpha blending.
//!
//! Honest layout note: the dispatched GPU integrator
//! (`gpu/shaders/particle_integrate.glsl`) does not consume
//! this SoA layout — it uses one interleaved 32-byte record
//! per particle (pos_life + vel_size) and a push-constant
//! subset (gravity/drag/sway/respawn). This descriptor remains
//! the staging contract for the full CPU force/collision
//! system; a shader consuming it directly is queued, and the
//! two layouts must not be described as byte-identical.

use crate::particle::{Emitter, Forces, ParticleSystem};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BufferKind {
    /// vec4: position xyz, size.
    PositionSize,
    /// vec4: velocity xyz, age.
    VelocityAge,
    /// vec4: lifetime, alpha, per-particle seed, pad (0).
    Meta,
}

impl BufferKind {
    pub fn binding(&self) -> u32 {
        match self {
            BufferKind::PositionSize => 0,
            BufferKind::VelocityAge => 1,
            BufferKind::Meta => 2,
        }
    }
    pub fn stride_bytes(&self) -> u32 {
        16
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
    pub workgroup_size: u32,
    pub buffers: Vec<BufferDesc>,
    /// Uniform block mirroring Emitter + Forces; layout in
    /// `uniform_layout`, bytes from `pack_uniforms`.
    pub uniform_bytes: usize,
}

impl ComputeDescriptor {
    pub fn for_system(capacity: usize, _emitter: &Emitter, _forces: &Forces) -> Self {
        let buffer = |kind: BufferKind| BufferDesc {
            kind,
            binding: kind.binding(),
            stride_bytes: kind.stride_bytes(),
            element_count: capacity,
        };
        Self {
            capacity,
            workgroup_size: 256,
            buffers: vec![
                buffer(BufferKind::PositionSize),
                buffer(BufferKind::VelocityAge),
                buffer(BufferKind::Meta),
            ],
            uniform_bytes: 128,
        }
    }

    pub fn dispatch_groups(&self) -> u32 {
        (self.capacity as u32).div_ceil(self.workgroup_size)
    }

    pub fn total_buffer_bytes(&self) -> usize {
        self.buffers.iter().map(|b| b.total_bytes()).sum()
    }

    /// Byte offset of a buffer's region inside a `pack_all`
    /// staging buffer (regions are capacity-sized, in binding
    /// order).
    pub fn staging_offset(&self, kind: BufferKind) -> usize {
        kind.binding() as usize * self.capacity * kind.stride_bytes() as usize
    }

    /// Human-readable uniform layout for the shader author.
    /// Must match `pack_uniforms` exactly (tested by offsets).
    pub fn uniform_layout(&self) -> &'static str {
        "vec4 emitter_pos_rate; vec4 emitter_dir_speed; vec4 gravity_drag; \
         vec4 wind_curl_strength; vec4 attractor_pos_strength; \
         vec4 lifetime_jitter_size_spread; vec4 dt_time_seed_capacity; \
         vec4 curl_scale_attractor_on_pad_pad;"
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

/// Pack one buffer's vec4s into `out` (little-endian f32).
/// Returns particles written: at most `alive` and at most
/// `out.len() / 16`.
pub fn pack_buffer(
    kind: BufferKind,
    system: &ParticleSystem,
    order: Option<&[u32]>,
    out: &mut [u8],
) -> usize {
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
            BufferKind::Meta => [
                system.lifetime[i],
                system.alpha[i],
                system.seed[i],
                0.0,
            ],
        };
        write_vec4(out, slot, value);
        written += 1;
    });
    written
}

/// Pack all three buffers into one staging buffer with
/// capacity-sized regions in binding order (see
/// `ComputeDescriptor::staging_offset`); `out` should be
/// `descriptor.total_buffer_bytes()` long. Only the alive
/// prefix of each region is written. Returns particles packed.
pub fn pack_all(
    descriptor: &ComputeDescriptor,
    system: &ParticleSystem,
    order: Option<&[u32]>,
    out: &mut [u8],
) -> usize {
    let mut written = 0;
    for kind in [
        BufferKind::PositionSize,
        BufferKind::VelocityAge,
        BufferKind::Meta,
    ] {
        let offset = descriptor.staging_offset(kind);
        let region_len = descriptor.capacity * kind.stride_bytes() as usize;
        if offset >= out.len() {
            break;
        }
        let end = (offset + region_len).min(out.len());
        written = pack_buffer(kind, system, order, &mut out[offset..end]);
    }
    written
}

/// Pack the 128-byte uniform block (eight vec4s, layout in
/// `ComputeDescriptor::uniform_layout`). The seed is stored as
/// its low 24 bits in an f32 (exact integer range), capacity
/// as f32; `misc.x` is curl scale and `misc.y` the attractor
/// enabled flag (attractor vec4 is zeroed when disabled).
pub fn pack_uniforms(
    emitter: &Emitter,
    forces: &Forces,
    dt: f32,
    time: f32,
    seed: u64,
    capacity: usize,
) -> [u8; 128] {
    let mut out = [0u8; 128];
    let (attractor_pos, attractor_strength, attractor_on) = match forces.attractor {
        Some((pos, strength)) => (pos, strength, 1.0),
        None => ([0.0; 3], 0.0, 0.0),
    };
    let vec4s: [[f32; 4]; 8] = [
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
        [forces.gravity[0], forces.gravity[1], forces.gravity[2], forces.drag],
        [forces.wind[0], forces.wind[1], forces.wind[2], forces.curl_strength],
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
            dt,
            time,
            (seed & 0x00FF_FFFF) as f32,
            capacity as f32,
        ],
        [forces.curl_scale, attractor_on, 0.0, 0.0],
    ];
    for (slot, value) in vec4s.iter().enumerate() {
        write_vec4(&mut out, slot, *value);
    }
    out
}
