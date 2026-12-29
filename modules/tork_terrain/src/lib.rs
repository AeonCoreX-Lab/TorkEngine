//! tork_terrain — terrain authoring core for TorkEngine
//! (own Rust implementation, zero dependencies).
//!
//! Terrain3D remains the editor terrain addon; this crate is the
//! measured-gap layer next to it (roadmap: editor terrain
//! sculpt/paint, evaluation-first): the authoring data model and
//! operations an editor plugin drives, with no editor dependency
//! so every behaviour is headless-testable.
//!
//! - [`heightfield`] + [`paint`]: heights and splat layers with
//!   a sum-to-one invariant; painted weights feed `tork_pcg`
//!   masks and material-parameter globals.
//! - [`brush`]: sculpt (raise/lower/smooth/flatten) and paint
//!   dabs with radial falloff, returning sparse deltas.
//! - [`command`]: command-pattern undo/redo; a stroke of many
//!   dabs coalesces into one undo step.
//! - [`chunk`]: chunk LOD meshes with aprons (skirts) hiding
//!   inter-LOD cracks; normals/splat from full resolution.
//! - [`grass`]: deterministic region grass scatter filtered by
//!   slope/height/paint layer.
//! - [`gpu_upload`]: interleaved vertex packing, dirty-chunk
//!   tracking (border/normal aware) and budgeted upload plans —
//!   the contract the RenderingDevice and editor-mesh consumers
//!   upload from, rebuilding only dirty chunks.
//!
//! Honest status: authoring core + GPU upload contract. The
//! Godot consumers live in `gpu/tork_terrain_rd.gd` (real
//! RenderingDevice buffers) and the editor plugin's chunked
//! `ArrayMesh` node with a 3D viewport brush; no Terrain3D
//! file-format interop yet.
//!
//! ```rust
//! use tork_terrain::brush::{Brush, SculptMode};
//! use tork_terrain::command::TerrainEditor;
//! use tork_terrain::Terrain;
//!
//! let mut editor = TerrainEditor::new(Terrain::new(33, 33, 1.0, [0.0, 0.0], 4).unwrap());
//! let brush = Brush::new([16.0, 16.0], 6.0, 2.0).unwrap();
//! editor.begin_stroke();
//! editor.sculpt(&brush, SculptMode::Raise).unwrap();
//! editor.paint(&brush, 1).unwrap();
//! editor.end_stroke();
//! assert!(editor.terrain.heightfield.sample_height(16.0, 16.0) > 0.0);
//! assert!(editor.undo());
//! assert_eq!(editor.terrain.heightfield.sample_height(16.0, 16.0), 0.0);
//! ```

#![forbid(unsafe_code)]

pub mod brush;
pub mod chunk;
pub mod command;
pub mod gpu_upload;
pub mod grass;
pub mod heightfield;
pub mod paint;

pub use chunk::{build_chunk_mesh, chunk_grid, lod_for_distance, ChunkCoord, ChunkMesh};
pub use gpu_upload::{DirtyChunks, PackedChunk, UploadPlan, UploadPlanner};
pub use grass::{scatter_grass, GrassInstance, GrassRegion};
pub use heightfield::Heightfield;
pub use paint::PaintLayers;

use std::fmt;

#[derive(Clone, Debug, PartialEq)]
pub enum TerrainError {
    BadDimensions { width: usize, depth: usize },
    BadCellSize(f32),
    HeightCount { expected: usize, got: usize },
    NonFinite(&'static str),
    BadLayerCount(usize),
    BadLayer(usize),
    BadBrushRadius(f32),
    BadBrushStrength(f32),
    BadChunkSize(usize),
    BadLod(u32),
    BadApronDepth(f32),
    ChunkNotMultipleOfStep { chunk_samples: usize, step: usize },
    ChunkOutOfRange { x: usize, z: usize },
    BadGrassRect,
    BadGrassDensity(f32),
}

impl fmt::Display for TerrainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for TerrainError {}

/// Heightfield + paint layers sharing one grid.
#[derive(Clone, Debug)]
pub struct Terrain {
    pub heightfield: Heightfield,
    pub paint: PaintLayers,
}

impl Terrain {
    pub fn new(
        width: usize,
        depth: usize,
        cell_size: f32,
        origin: [f32; 2],
        paint_layers: usize,
    ) -> Result<Self, TerrainError> {
        Ok(Self {
            heightfield: Heightfield::new(width, depth, cell_size, origin)?,
            paint: PaintLayers::new(width, depth, paint_layers)?,
        })
    }
}
