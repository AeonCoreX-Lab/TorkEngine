//! GPU upload contract: packing layout, dirty-chunk tracking
//! (border/normal neighbours), budgeted plans, and editor
//! integration (dabs + undo/redo dirty only touched chunks).

use tork_terrain::brush::{Brush, SculptMode};
use tork_terrain::chunk::ChunkCoord;
use tork_terrain::command::TerrainEditor;
use tork_terrain::gpu_upload::{
    pack_chunk_mesh, DirtyChunks, UploadPlanner, OFFSET_NORMAL, OFFSET_POSITION, OFFSET_SPLAT,
    OFFSET_UV, VERTEX_STRIDE_BYTES,
};
use tork_terrain::{build_chunk_mesh, Terrain};

fn terrain() -> Terrain {
    Terrain::new(65, 65, 1.0, [0.0, 0.0], 4).unwrap()
}

fn f32_at(bytes: &[u8], vertex: usize, field: usize) -> f32 {
    let off = vertex * VERTEX_STRIDE_BYTES + field * 4;
    f32::from_le_bytes(bytes[off..off + 4].try_into().unwrap())
}

#[test]
fn packing_layout_matches_chunk_mesh() {
    let mut t = terrain();
    t.heightfield.set_height(10, 12, 3.5);
    let mesh = build_chunk_mesh(&t, ChunkCoord { x: 0, z: 0 }, 32, 0, 2.0).unwrap();
    let packed = pack_chunk_mesh(ChunkCoord { x: 0, z: 0 }, 0, &mesh);
    assert_eq!(packed.vertex_count, mesh.positions.len());
    assert_eq!(packed.index_count, mesh.indices.len());
    assert_eq!(packed.vertex_bytes.len(), packed.vertex_count * 48);
    assert_eq!(packed.index_bytes.len(), packed.index_count * 4);
    for i in [0, 5, mesh.positions.len() - 1] {
        assert_eq!(
            f32_at(&packed.vertex_bytes, i, OFFSET_POSITION),
            mesh.positions[i][0]
        );
        assert_eq!(
            f32_at(&packed.vertex_bytes, i, OFFSET_POSITION + 1),
            mesh.positions[i][1]
        );
        assert_eq!(
            f32_at(&packed.vertex_bytes, i, OFFSET_NORMAL + 1),
            mesh.normals[i][1]
        );
        assert_eq!(f32_at(&packed.vertex_bytes, i, OFFSET_UV), mesh.uvs[i][0]);
        let splat_sum: f32 = (0..4)
            .map(|c| f32_at(&packed.vertex_bytes, i, OFFSET_SPLAT + c))
            .sum();
        assert!(
            (splat_sum - 1.0).abs() < 1e-5,
            "splat sums to 1: {splat_sum}"
        );
    }
    // AABB covers the apron drop.
    assert!(packed.aabb_min[1] <= -2.0 + 1e-6);
    assert!(packed.aabb_max[1] >= 3.5 - 1e-6);
    // Indices round-trip.
    let first = u32::from_le_bytes(packed.index_bytes[0..4].try_into().unwrap());
    assert_eq!(first, mesh.indices[0]);
}

#[test]
fn dirty_sample_border_and_normal_neighbours() {
    let t = terrain(); // 65x65, chunk 32 -> 2x2 chunks
    let mut dirty = DirtyChunks::new();
    dirty.mark_sample(&t, 32, 16, 16); // chunk interior
    assert_eq!(dirty.sorted(), vec![ChunkCoord { x: 0, z: 0 }]);

    dirty.clear();
    dirty.mark_sample(&t, 32, 32, 16); // shared border sample
    assert!(dirty.contains(ChunkCoord { x: 0, z: 0 }));
    assert!(
        dirty.contains(ChunkCoord { x: 1, z: 0 }),
        "border dirties neighbour"
    );

    dirty.clear();
    dirty.mark_sample(&t, 32, 31, 16); // feeds border normal
    assert!(
        dirty.contains(ChunkCoord { x: 1, z: 0 }),
        "normal neighbour dirtied"
    );

    dirty.clear();
    dirty.mark_sample(&t, 32, 32, 32); // four-chunk corner
    assert_eq!(dirty.len(), 4);

    dirty.clear();
    dirty.mark_sample(&t, 32, 64, 64); // far field edge
    assert_eq!(
        dirty.sorted(),
        vec![ChunkCoord { x: 1, z: 1 }],
        "far edge is not a shared border"
    );

    dirty.clear();
    dirty.mark_all(&t, 32);
    assert_eq!(dirty.len(), 4);
    assert_eq!(dirty.take_sorted().len(), 4);
    assert!(dirty.is_empty());
}

#[test]
fn dirty_world_rect_covers_brush_footprint_only() {
    let t = Terrain::new(129, 129, 1.0, [0.0, 0.0], 2).unwrap(); // 4x4 chunks
    let mut dirty = DirtyChunks::new();
    dirty.mark_world_rect(&t, 32, [40.0, 40.0], [56.0, 56.0]);
    assert!(dirty.contains(ChunkCoord { x: 1, z: 1 }));
    assert!(!dirty.contains(ChunkCoord { x: 3, z: 3 }));
    assert!(dirty.len() <= 4, "rect stays local: {:?}", dirty.sorted());
}

#[test]
fn budgeted_plan_defers_and_always_progresses() {
    let t = terrain();
    let planner = UploadPlanner::new(32, 2.0).unwrap();
    let mut dirty = DirtyChunks::new();
    dirty.mark_all(&t, 32);

    // Zero budget: exactly one chunk planned, rest deferred.
    let plan = planner.plan_budgeted(&t, &mut dirty, 0, |_| 0).unwrap();
    assert_eq!(plan.chunks.len(), 1);
    assert_eq!(plan.deferred_chunks, 3);
    assert_eq!(dirty.len(), 3);
    assert_eq!(plan.uploaded_bytes, plan.chunks[0].total_bytes());

    // Full budget drains the rest; LOD choice is honoured.
    let plan = planner
        .plan_budgeted(&t, &mut dirty, usize::MAX, |c| if c.x == 1 { 1 } else { 0 })
        .unwrap();
    assert_eq!(plan.chunks.len(), 3);
    assert!(dirty.is_empty());
    let lod1 = plan.chunks.iter().find(|c| c.coord.x == 1).unwrap();
    assert_eq!(lod1.lod, 1);
    let lod0 = plan.chunks.iter().find(|c| c.coord.x == 0).unwrap();
    assert!(
        lod1.vertex_count < lod0.vertex_count,
        "coarser LOD packs fewer vertices"
    );

    assert!(UploadPlanner::new(0, 1.0).is_err());
    assert!(UploadPlanner::new(32, -1.0).is_err());
}

#[test]
fn editor_dabs_and_undo_dirty_only_touched_chunks() {
    let mut editor = TerrainEditor::new(Terrain::new(129, 129, 1.0, [0.0, 0.0], 4).unwrap());
    assert_eq!(editor.dirty_chunks().len(), 16, "first upload is all-dirty");
    editor.dirty_chunks_mut().clear();

    let brush = Brush::new([16.0, 16.0], 6.0, 2.0).unwrap();
    editor.begin_stroke();
    editor.sculpt(&brush, SculptMode::Raise).unwrap();
    editor.paint(&brush, 2).unwrap();
    editor.end_stroke();
    assert_eq!(
        editor.dirty_chunks().sorted(),
        vec![ChunkCoord { x: 0, z: 0 }],
        "small stroke dirties one chunk, not the terrain"
    );

    // Undo/redo re-dirty the same chunk after an upload drained it.
    editor.dirty_chunks_mut().clear();
    assert!(editor.undo());
    assert_eq!(
        editor.dirty_chunks().sorted(),
        vec![ChunkCoord { x: 0, z: 0 }]
    );
    editor.dirty_chunks_mut().clear();
    assert!(editor.redo());
    assert_eq!(
        editor.dirty_chunks().sorted(),
        vec![ChunkCoord { x: 0, z: 0 }]
    );

    // Chunk-size change invalidates everything.
    editor.set_chunk_samples(64);
    assert_eq!(editor.dirty_chunks().len(), 4);
}
