//! GPU upload contract for chunked terrain meshes.
//!
//! The CPU authoring core ([`crate::chunk`]) builds chunk meshes;
//! this module is the bridge a renderer consumes:
//!
//! - **Interleaved vertex layout** ([`VERTEX_STRIDE_BYTES`]):
//!   position `vec3`, normal `vec3`, terrain UV `vec2`, splat
//!   weights `vec4` (paint layers 0..4; layers 4..8 ride a second
//!   splat texture in the editor material, full weights stay in
//!   [`crate::PaintLayers`]). Little-endian `f32`, matching the
//!   Godot RenderingDevice vertex attributes the wiring declares
//!   (`R32G32B32`, `R32G32B32`, `R32G32`, `R32G32B32A32`).
//! - **Dirty-chunk tracking** ([`DirtyChunks`]): every edit marks
//!   only the chunks whose vertices (or full-resolution normals /
//!   aprons) can change. A sample on a chunk border also dirties
//!   the neighbouring chunk, because both chunks share that border
//!   sample and each chunk's apron duplicates it; a sample one cell
//!   inside a border dirties the neighbour too, since the border
//!   vertex normal is a central difference over it.
//! - **Budgeted upload plans** ([`UploadPlanner`]): pack dirty
//!   chunks in deterministic order until a byte budget is spent;
//!   the remainder stays dirty for the next frame, so a large
//!   stroke never stalls one frame on a full-terrain re-upload.
//!   At least one chunk is always planned when any are dirty
//!   (progress guarantee), even if it alone exceeds the budget.
//!
//! Honest limits: this is the packing/planning contract, not a
//! renderer. The Godot consumers are `gpu/tork_terrain_rd.gd`
//! (RenderingDevice vertex/index buffers + offscreen draw proof)
//! and the editor's chunked `ArrayMesh` node
//! (`terrain_mesh.gd`); both rebuild/upload only dirty chunks.

use std::collections::BTreeSet;

use crate::chunk::{build_chunk_mesh, chunk_grid, ChunkCoord, ChunkMesh};
use crate::{Terrain, TerrainError};

/// Bytes per interleaved vertex: pos3 + normal3 + uv2 + splat4.
pub const VERTEX_STRIDE_BYTES: usize = 12 * 4;
/// Float offsets of each attribute inside one vertex.
pub const OFFSET_POSITION: usize = 0;
pub const OFFSET_NORMAL: usize = 3;
pub const OFFSET_UV: usize = 6;
pub const OFFSET_SPLAT: usize = 8;

/// One chunk packed for GPU upload.
#[derive(Clone, Debug, PartialEq)]
pub struct PackedChunk {
    pub coord: ChunkCoord,
    pub lod: u32,
    pub vertex_count: usize,
    pub index_count: usize,
    /// Interleaved vertices, [`VERTEX_STRIDE_BYTES`] each.
    pub vertex_bytes: Vec<u8>,
    /// `u32` indices, little-endian.
    pub index_bytes: Vec<u8>,
    /// World-space bounds (apron included) for frustum culling.
    pub aabb_min: [f32; 3],
    pub aabb_max: [f32; 3],
}

impl PackedChunk {
    pub fn total_bytes(&self) -> usize {
        self.vertex_bytes.len() + self.index_bytes.len()
    }
}

/// Pack a built chunk mesh into interleaved GPU bytes.
pub fn pack_chunk_mesh(coord: ChunkCoord, lod: u32, mesh: &ChunkMesh) -> PackedChunk {
    let mut vertex_bytes = Vec::with_capacity(mesh.positions.len() * VERTEX_STRIDE_BYTES);
    let mut aabb_min = [f32::INFINITY; 3];
    let mut aabb_max = [f32::NEG_INFINITY; 3];
    for i in 0..mesh.positions.len() {
        let p = mesh.positions[i];
        for axis in 0..3 {
            aabb_min[axis] = aabb_min[axis].min(p[axis]);
            aabb_max[axis] = aabb_max[axis].max(p[axis]);
        }
        let fields = [
            p[0],
            p[1],
            p[2],
            mesh.normals[i][0],
            mesh.normals[i][1],
            mesh.normals[i][2],
            mesh.uvs[i][0],
            mesh.uvs[i][1],
            mesh.splat[i][0],
            mesh.splat[i][1],
            mesh.splat[i][2],
            mesh.splat[i][3],
        ];
        for value in fields {
            vertex_bytes.extend_from_slice(&value.to_le_bytes());
        }
    }
    if mesh.positions.is_empty() {
        aabb_min = [0.0; 3];
        aabb_max = [0.0; 3];
    }
    let mut index_bytes = Vec::with_capacity(mesh.indices.len() * 4);
    for index in &mesh.indices {
        index_bytes.extend_from_slice(&index.to_le_bytes());
    }
    PackedChunk {
        coord,
        lod,
        vertex_count: mesh.positions.len(),
        index_count: mesh.indices.len(),
        vertex_bytes,
        index_bytes,
        aabb_min,
        aabb_max,
    }
}

/// Set of chunks whose GPU buffers are stale. Deterministic
/// (sorted) iteration so upload order is stable across frames
/// and machines.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DirtyChunks {
    set: BTreeSet<(usize, usize)>,
}

impl DirtyChunks {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.set.is_empty()
    }

    pub fn len(&self) -> usize {
        self.set.len()
    }

    pub fn clear(&mut self) {
        self.set.clear();
    }

    pub fn contains(&self, coord: ChunkCoord) -> bool {
        self.set.contains(&(coord.x, coord.z))
    }

    pub fn mark(&mut self, coord: ChunkCoord) {
        self.set.insert((coord.x, coord.z));
    }

    /// Mark every chunk of the terrain (first upload, resize,
    /// import, LOD scheme change).
    pub fn mark_all(&mut self, terrain: &Terrain, chunk_samples: usize) {
        let (chunks_x, chunks_z) = chunk_grid(terrain, chunk_samples);
        for z in 0..chunks_z {
            for x in 0..chunks_x {
                self.set.insert((x, z));
            }
        }
    }

    /// Mark the chunk(s) affected by one changed grid sample.
    /// Border samples are shared between chunks and feed the
    /// neighbour's apron; samples adjacent to a border feed the
    /// border vertex normal (central difference), so both cases
    /// dirty the neighbour as well.
    pub fn mark_sample(
        &mut self,
        terrain: &Terrain,
        chunk_samples: usize,
        sample_x: usize,
        sample_z: usize,
    ) {
        let cs = chunk_samples.max(1);
        let hf = &terrain.heightfield;
        let (chunks_x, chunks_z) = chunk_grid(terrain, cs);
        let base_x = (sample_x / cs).min(chunks_x.saturating_sub(1));
        let base_z = (sample_z / cs).min(chunks_z.saturating_sub(1));
        // Candidate chunk columns: the owning chunk, plus the
        // neighbour when the sample is on or next to a border.
        let mut cols = vec![base_x];
        let local_x = sample_x % cs;
        // The far field edge (last sample) is not a shared
        // border: it must not pull in the previous chunk.
        if local_x <= 1 && base_x > 0 && sample_x + 1 < hf.width() {
            cols.push(base_x - 1);
        }
        if local_x + 1 >= cs && base_x + 1 < chunks_x {
            cols.push(base_x + 1);
        }
        // The far field edge is the last chunk's border even when
        // the grid is not a chunk multiple; no neighbour beyond it.
        let mut rows = vec![base_z];
        let local_z = sample_z % cs;
        if local_z <= 1 && base_z > 0 && sample_z + 1 < hf.depth() {
            rows.push(base_z - 1);
        }
        if local_z + 1 >= cs && base_z + 1 < chunks_z {
            rows.push(base_z + 1);
        }
        for &cz in &rows {
            for &cx in &cols {
                self.set.insert((cx, cz));
            }
        }
    }

    /// Mark every chunk intersecting a world-space rectangle
    /// (brush footprint), expanded by one cell for normals.
    pub fn mark_world_rect(
        &mut self,
        terrain: &Terrain,
        chunk_samples: usize,
        min: [f32; 2],
        max: [f32; 2],
    ) {
        let hf = &terrain.heightfield;
        let pad = hf.cell_size();
        let [gx0, gz0] = hf.world_to_grid(min[0] - pad, min[1] - pad);
        let [gx1, gz1] = hf.world_to_grid(max[0] + pad, max[1] + pad);
        let x_lo = (gx0.floor() as i64).clamp(0, hf.width() as i64 - 1) as usize;
        let z_lo = (gz0.floor() as i64).clamp(0, hf.depth() as i64 - 1) as usize;
        let x_hi = (gx1.ceil() as i64).clamp(0, hf.width() as i64 - 1) as usize;
        let z_hi = (gz1.ceil() as i64).clamp(0, hf.depth() as i64 - 1) as usize;
        // Border samples of the rect cover the chunk span; the
        // interior cannot dirty chunks the border does not.
        for &(sx, sz) in &[(x_lo, z_lo), (x_hi, z_lo), (x_lo, z_hi), (x_hi, z_hi)] {
            self.mark_sample(terrain, chunk_samples, sx, sz);
        }
        let cs = chunk_samples.max(1);
        for cz in (z_lo / cs)..=(z_hi / cs) {
            for cx in (x_lo / cs)..=(x_hi / cs) {
                self.set.insert((cx, cz));
            }
        }
    }

    /// Sorted snapshot without draining (upload preview / stats).
    pub fn sorted(&self) -> Vec<ChunkCoord> {
        self.set.iter().map(|&(x, z)| ChunkCoord { x, z }).collect()
    }

    /// Drain in sorted order.
    pub fn take_sorted(&mut self) -> Vec<ChunkCoord> {
        let out = self.sorted();
        self.set.clear();
        out
    }
}

/// Result of one budgeted upload plan.
#[derive(Clone, Debug, Default)]
pub struct UploadPlan {
    pub chunks: Vec<PackedChunk>,
    pub uploaded_bytes: usize,
    /// Dirty chunks left for later frames by the budget.
    pub deferred_chunks: usize,
}

/// Packs dirty chunks for upload at a fixed chunking scheme.
/// LOD is chosen per chunk by the caller (camera distance via
/// [`crate::chunk::lod_for_distance`]); the planner only packs.
#[derive(Clone, Copy, Debug)]
pub struct UploadPlanner {
    pub chunk_samples: usize,
    pub apron_depth: f32,
}

impl UploadPlanner {
    pub fn new(chunk_samples: usize, apron_depth: f32) -> Result<Self, TerrainError> {
        if chunk_samples == 0 {
            return Err(TerrainError::BadChunkSize(chunk_samples));
        }
        if !apron_depth.is_finite() || apron_depth < 0.0 {
            return Err(TerrainError::BadApronDepth(apron_depth));
        }
        Ok(Self {
            chunk_samples,
            apron_depth,
        })
    }

    /// Pack one chunk at `lod`.
    pub fn pack(
        &self,
        terrain: &Terrain,
        coord: ChunkCoord,
        lod: u32,
    ) -> Result<PackedChunk, TerrainError> {
        let mesh = build_chunk_mesh(terrain, coord, self.chunk_samples, lod, self.apron_depth)?;
        Ok(pack_chunk_mesh(coord, lod, &mesh))
    }

    /// Pack dirty chunks (sorted order) until `byte_budget` is
    /// spent. Planned chunks are removed from `dirty`; deferred
    /// chunks stay dirty. `lod_for` picks each chunk's LOD.
    /// A zero budget still plans one chunk (progress guarantee);
    /// pass `usize::MAX` for a full upload.
    pub fn plan_budgeted(
        &self,
        terrain: &Terrain,
        dirty: &mut DirtyChunks,
        byte_budget: usize,
        mut lod_for: impl FnMut(ChunkCoord) -> u32,
    ) -> Result<UploadPlan, TerrainError> {
        let mut plan = UploadPlan::default();
        for coord in dirty.sorted() {
            let packed = self.pack(terrain, coord, lod_for(coord))?;
            let bytes = packed.total_bytes();
            if !plan.chunks.is_empty() && plan.uploaded_bytes + bytes > byte_budget {
                plan.deferred_chunks += 1;
                continue;
            }
            plan.uploaded_bytes += bytes;
            plan.chunks.push(packed);
            dirty.set.remove(&(coord.x, coord.z));
        }
        Ok(plan)
    }
}
