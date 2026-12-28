//! Conservative CPU culling reference: the exact tests a future
//! RenderingDevice compute pass must mirror. Conservative means a
//! meshlet that might be visible is kept; only provably-invisible
//! meshlets are dropped. This crate dispatches nothing on a GPU.

use crate::cluster::{Bounds, MeshletSet};

/// Plane `normal . p + d >= 0` is the inside half-space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plane {
    pub normal: [f32; 3],
    pub d: f32,
}

impl Plane {
    pub fn new(normal: [f32; 3], d: f32) -> Self {
        let len = (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2])
            .sqrt()
            .max(f32::EPSILON);
        Self { normal: [normal[0] / len, normal[1] / len, normal[2] / len], d: d / len }
    }
    fn distance(&self, p: [f32; 3]) -> f32 {
        self.normal[0] * p[0] + self.normal[1] * p[1] + self.normal[2] * p[2] + self.d
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Frustum {
    pub planes: [Plane; 6],
}

impl Frustum {
    /// Frustum that contains everything (tests / culling disabled).
    pub fn unbounded() -> Self {
        let p = Plane { normal: [1.0, 0.0, 0.0], d: 1.0e30 };
        Self { planes: [p; 6] }
    }
    pub fn sphere_visible(&self, center: [f32; 3], radius: f32) -> bool {
        self.planes.iter().all(|pl| pl.distance(center) >= -radius)
    }
}

/// meshoptimizer normal-cone backface test (sphere form, no apex
/// singularity): true only when every triangle in the cluster is
/// provably backfacing from `camera`.
pub fn cone_backfacing(bounds: &Bounds, camera: [f32; 3]) -> bool {
    if bounds.cone_cutoff >= 1.0 {
        return false;
    }
    let delta = [
        bounds.center[0] - camera[0],
        bounds.center[1] - camera[1],
        bounds.center[2] - camera[2],
    ];
    let dist = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
    let dot = delta[0] * bounds.cone_axis[0]
        + delta[1] * bounds.cone_axis[1]
        + delta[2] * bounds.cone_axis[2];
    dot >= bounds.cone_cutoff * dist + bounds.radius
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CullStats {
    pub total: usize,
    pub frustum_culled: usize,
    pub cone_culled: usize,
    pub visible: usize,
}

/// Visible meshlet indices, in order, plus why the rest were dropped.
pub fn cull_meshlets(
    set: &MeshletSet,
    frustum: &Frustum,
    camera: [f32; 3],
    cone_culling: bool,
) -> (Vec<u32>, CullStats) {
    let mut visible = Vec::new();
    let mut stats = CullStats { total: set.meshlets.len(), ..Default::default() };
    for (i, m) in set.meshlets.iter().enumerate() {
        if !frustum.sphere_visible(m.bounds.center, m.bounds.radius) {
            stats.frustum_culled += 1;
        } else if cone_culling && cone_backfacing(&m.bounds, camera) {
            stats.cone_culled += 1;
        } else {
            visible.push(i as u32);
        }
    }
    stats.visible = visible.len();
    (visible, stats)
}

/// `VkDrawIndexedIndirectCommand` layout, matching tork_hiz's
/// `DrawIndexedIndirect` field for field so both culling layers
/// feed the same indirect buffer shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct DrawIndexedIndirect {
    pub index_count: u32,
    pub instance_count: u32,
    pub first_index: u32,
    pub vertex_offset: i32,
    pub first_instance: u32,
}

/// Indirect commands for the visible meshlets over the buffer from
/// [`MeshletSet::expand_indices`].
pub fn indirect_commands(set: &MeshletSet, visible: &[u32]) -> Vec<DrawIndexedIndirect> {
    let mut first_index = vec![0u32; set.meshlets.len()];
    let mut running = 0u32;
    for (i, m) in set.meshlets.iter().enumerate() {
        first_index[i] = running;
        running += m.triangle_count * 3;
    }
    visible
        .iter()
        .filter_map(|&i| set.meshlets.get(i as usize).map(|m| (i, m)))
        .map(|(i, m)| DrawIndexedIndirect {
            index_count: m.triangle_count * 3,
            instance_count: 1,
            first_index: first_index[i as usize],
            vertex_offset: 0,
            first_instance: i,
        })
        .collect()
}
