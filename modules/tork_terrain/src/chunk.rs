//! Chunked LOD meshes with aprons (skirts).
//!
//! The heightfield is split into square chunks of
//! `chunk_samples` grid steps. Each chunk builds a mesh at an
//! LOD step of `1 << lod` samples; around its border an *apron*
//! ring duplicates the border vertices dropped by `apron_depth`,
//! hiding the cracks that appear where a fine chunk meets a
//! coarse neighbour (the standard skirt solution — no stitching
//! index surgery, works at any neighbour LOD difference).
//!
//! Normals and paint weights always come from the full-resolution
//! field, so lighting/splat do not pop when LOD changes.

use crate::{Terrain, TerrainError};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ChunkCoord {
    pub x: usize,
    pub z: usize,
}

#[derive(Clone, Debug, Default)]
pub struct ChunkMesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// Terrain-space UV (0..1 across the whole heightfield).
    pub uvs: Vec<[f32; 2]>,
    /// Per-vertex paint weights, padded/truncated to 4 channels
    /// for a single splat texture fetch; full weights stay in
    /// [`crate::PaintLayers`].
    pub splat: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
    /// Vertices before the apron ring starts.
    pub surface_vertex_count: usize,
}

impl ChunkMesh {
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }
}

/// LOD for a chunk whose centre is `distance` from the camera:
/// level 0 inside `lod0_distance`, doubling per level, capped.
pub fn lod_for_distance(distance: f32, lod0_distance: f32, max_lod: u32) -> u32 {
    if !distance.is_finite() || distance <= lod0_distance.max(1.0) {
        return 0;
    }
    let ratio = distance / lod0_distance.max(1.0);
    (ratio.log2().floor() as i64).clamp(0, max_lod as i64) as u32
}

/// Number of chunks needed to cover the field at `chunk_samples`
/// grid steps per chunk edge (chunks share border samples).
pub fn chunk_grid(terrain: &Terrain, chunk_samples: usize) -> (usize, usize) {
    let cs = chunk_samples.max(1);
    let hf = &terrain.heightfield;
    ((hf.width() - 1).div_ceil(cs), (hf.depth() - 1).div_ceil(cs))
}

/// Build one chunk mesh. `chunk_samples` must be a multiple of
/// the LOD step so vertices land on grid samples; the last
/// chunk row/column clamps to the field edge.
pub fn build_chunk_mesh(
    terrain: &Terrain,
    coord: ChunkCoord,
    chunk_samples: usize,
    lod: u32,
    apron_depth: f32,
) -> Result<ChunkMesh, TerrainError> {
    if chunk_samples == 0 {
        return Err(TerrainError::BadChunkSize(chunk_samples));
    }
    if lod > 10 {
        return Err(TerrainError::BadLod(lod));
    }
    if !apron_depth.is_finite() || apron_depth < 0.0 {
        return Err(TerrainError::BadApronDepth(apron_depth));
    }
    let step = 1usize << lod;
    if chunk_samples % step != 0 {
        return Err(TerrainError::ChunkNotMultipleOfStep {
            chunk_samples,
            step,
        });
    }
    let hf = &terrain.heightfield;
    let (chunks_x, chunks_z) = chunk_grid(terrain, chunk_samples);
    if coord.x >= chunks_x || coord.z >= chunks_z {
        return Err(TerrainError::ChunkOutOfRange {
            x: coord.x,
            z: coord.z,
        });
    }
    let gx0 = coord.x * chunk_samples;
    let gz0 = coord.z * chunk_samples;
    let gx1 = (gx0 + chunk_samples).min(hf.width() - 1);
    let gz1 = (gz0 + chunk_samples).min(hf.depth() - 1);
    // Sample columns/rows for this chunk, always including the
    // far edge even when the clamped span is not a step multiple.
    let cols = axis_samples(gx0, gx1, step);
    let rows = axis_samples(gz0, gz1, step);
    let nx = cols.len();
    let nz = rows.len();

    let mut mesh = ChunkMesh::default();
    let push_vertex = |mesh: &mut ChunkMesh, gx: usize, gz: usize, drop: f32| {
        let w = hf.sample_world(gx, gz);
        mesh.positions
            .push([w[0], hf.height_at(gx, gz) - drop, w[1]]);
        mesh.normals.push(hf.normal_at(gx, gz));
        mesh.uvs.push([
            gx as f32 / (hf.width() - 1) as f32,
            gz as f32 / (hf.depth() - 1) as f32,
        ]);
        let weights = terrain.paint.weights_at(gx, gz);
        let mut splat = [0.0f32; 4];
        for (i, s) in splat.iter_mut().enumerate() {
            *s = weights.get(i).copied().unwrap_or(0.0);
        }
        mesh.splat.push(splat);
    };

    for &gz in &rows {
        for &gx in &cols {
            push_vertex(&mut mesh, gx, gz, 0.0);
        }
    }
    mesh.surface_vertex_count = mesh.positions.len();

    // Surface indices (counter-clockwise seen from above, +Y up,
    // x right, z toward viewer: a, c, b / b, c, d winding).
    for r in 0..nz - 1 {
        for c in 0..nx - 1 {
            let a = (r * nx + c) as u32;
            let b = a + 1;
            let cc = a + nx as u32;
            let d = cc + 1;
            mesh.indices.extend_from_slice(&[a, cc, b, b, cc, d]);
        }
    }

    if apron_depth > 0.0 {
        // Border loop in order: top row L->R, right col T->B,
        // bottom row R->L, left col B->T (no repeated corners).
        let mut border: Vec<(usize, usize, u32)> = Vec::new();
        for c in 0..nx {
            border.push((cols[c], rows[0], c as u32));
        }
        for r in 1..nz {
            border.push((cols[nx - 1], rows[r], (r * nx + nx - 1) as u32));
        }
        for c in (0..nx - 1).rev() {
            border.push((cols[c], rows[nz - 1], ((nz - 1) * nx + c) as u32));
        }
        for r in (1..nz - 1).rev() {
            border.push((cols[0], rows[r], (r * nx) as u32));
        }
        let apron_start = mesh.positions.len() as u32;
        for &(gx, gz, _) in &border {
            push_vertex(&mut mesh, gx, gz, apron_depth);
        }
        let n = border.len() as u32;
        for i in 0..n {
            let j = (i + 1) % n;
            let top_i = border[i as usize].2;
            let top_j = border[j as usize].2;
            let bot_i = apron_start + i;
            let bot_j = apron_start + j;
            // Outward-facing skirt quad.
            mesh.indices
                .extend_from_slice(&[top_i, bot_i, top_j, top_j, bot_i, bot_j]);
        }
    }
    Ok(mesh)
}

fn axis_samples(start: usize, end: usize, step: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let mut v = start;
    while v < end {
        out.push(v);
        v += step;
    }
    out.push(end);
    out
}
