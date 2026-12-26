//! Compute-shader port descriptor (QUEUED): the buffer layout and
//! dispatch shape the GPU implementation will use, derived from
//! the CPU reference so both agree on data. No shader is compiled
//! or dispatched by this crate yet — this is the contract.

use crate::particle::{Emitter, Forces};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BufferKind {
    /// vec4 position + size.
    PositionSize,
    /// vec4 velocity + age.
    VelocityAge,
    /// vec4 lifetime, alpha, seed, pad.
    Meta,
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
    /// Uniform block mirroring Emitter + Forces (std140-ish layout
    /// documented in `uniform_layout`).
    pub uniform_bytes: usize,
}

impl ComputeDescriptor {
    pub fn for_system(capacity: usize, _emitter: &Emitter, _forces: &Forces) -> Self {
        Self {
            capacity,
            workgroup_size: 256,
            buffers: vec![
                BufferDesc { kind: BufferKind::PositionSize, binding: 0, stride_bytes: 16, element_count: capacity },
                BufferDesc { kind: BufferKind::VelocityAge, binding: 1, stride_bytes: 16, element_count: capacity },
                BufferDesc { kind: BufferKind::Meta, binding: 2, stride_bytes: 16, element_count: capacity },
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

    /// Human-readable uniform layout for the shader author.
    pub fn uniform_layout(&self) -> &'static str {
        "vec4 emitter_pos_rate; vec4 emitter_dir_speed; vec4 gravity_drag; \
         vec4 wind_curl_strength; vec4 attractor_pos_strength; \
         vec4 lifetime_jitter_size_spread; vec4 dt_time_seed_capacity; vec4 pad;"
    }
}
