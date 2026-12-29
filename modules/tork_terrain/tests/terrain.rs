use tork_terrain::brush::{Brush, Falloff, SculptMode};
use tork_terrain::chunk::{build_chunk_mesh, chunk_grid, lod_for_distance, ChunkCoord};
use tork_terrain::command::TerrainEditor;
use tork_terrain::grass::{scatter_grass, GrassRegion};
use tork_terrain::Terrain;

fn flat() -> Terrain {
    Terrain::new(65, 65, 1.0, [0.0, 0.0], 4).unwrap()
}

#[test]
fn sculpt_raise_falloff_and_undo_redo() {
    let mut ed = TerrainEditor::new(flat());
    let brush = Brush::new([32.0, 32.0], 8.0, 3.0).unwrap();
    let touched = ed.sculpt(&brush, SculptMode::Raise).unwrap();
    assert!(touched > 50);
    let centre = ed.terrain.heightfield.sample_height(32.0, 32.0);
    let edge = ed.terrain.heightfield.sample_height(39.0, 32.0);
    assert!((centre - 3.0).abs() < 1e-5, "centre {centre}");
    assert!(edge > 0.0 && edge < centre);
    assert_eq!(ed.terrain.heightfield.sample_height(0.0, 0.0), 0.0);
    assert!(ed.undo());
    assert_eq!(ed.terrain.heightfield.sample_height(32.0, 32.0), 0.0);
    assert!(ed.redo());
    assert!((ed.terrain.heightfield.sample_height(32.0, 32.0) - 3.0).abs() < 1e-5);
}

#[test]
fn stroke_coalesces_to_one_undo_step() {
    let mut ed = TerrainEditor::new(flat());
    ed.begin_stroke();
    for i in 0..5 {
        let b = Brush::new([20.0 + i as f32 * 2.0, 32.0], 5.0, 1.0).unwrap();
        ed.sculpt(&b, SculptMode::Raise).unwrap();
        ed.paint(&b, 2).unwrap();
    }
    assert!(!ed.undo(), "undo blocked mid-stroke");
    let touched = ed.end_stroke();
    assert!(touched > 0);
    assert_eq!(ed.undo_depth(), 1);
    assert!(ed.undo());
    assert!(ed.terrain.heightfield.heights().iter().all(|h| *h == 0.0));
    assert_eq!(ed.terrain.paint.weight_at(24, 32, 2), 0.0);
    assert!(ed.redo());
    assert!(ed.terrain.heightfield.sample_height(24.0, 32.0) > 0.0);
}

#[test]
fn paint_keeps_sum_to_one_and_flatten_smooth_work() {
    let mut ed = TerrainEditor::new(flat());
    let b = Brush::new([32.0, 32.0], 10.0, 1.0).unwrap();
    ed.paint(&b, 1).unwrap();
    ed.paint(&b, 3).unwrap();
    for z in 0..65 {
        for x in 0..65 {
            let sum: f32 = ed.terrain.paint.weights_at(x, z).iter().sum();
            assert!((sum - 1.0).abs() < 1e-5, "sum {sum} at {x},{z}");
        }
    }
    assert!(ed.terrain.paint.weight_at(32, 32, 3) > 0.4);
    // Flatten to 5 then smooth a spike down.
    ed.sculpt(&b, SculptMode::Flatten { target: 5.0 }).unwrap();
    assert!((ed.terrain.heightfield.sample_height(32.0, 32.0) - 5.0).abs() < 0.01);
    let spike = Brush {
        falloff: Falloff::Constant,
        ..Brush::new([32.0, 32.0], 1.5, 10.0).unwrap()
    };
    ed.sculpt(&spike, SculptMode::Raise).unwrap();
    let before = ed.terrain.heightfield.sample_height(32.0, 32.0);
    ed.sculpt(&b, SculptMode::Smooth).unwrap();
    assert!(ed.terrain.heightfield.sample_height(32.0, 32.0) < before);
}

#[test]
fn history_limit_and_redo_invalidation() {
    let mut ed = TerrainEditor::with_history_limit(flat(), 3);
    for i in 0..6 {
        let b = Brush::new([10.0 + i as f32 * 8.0, 32.0], 3.0, 1.0).unwrap();
        ed.sculpt(&b, SculptMode::Raise).unwrap();
    }
    assert_eq!(ed.undo_depth(), 3);
    assert!(ed.undo());
    assert_eq!(ed.redo_depth(), 1);
    let b = Brush::new([32.0, 10.0], 3.0, 1.0).unwrap();
    ed.sculpt(&b, SculptMode::Lower).unwrap();
    assert_eq!(ed.redo_depth(), 0, "new edit clears redo");
    assert!(Terrain::new(1, 8, 1.0, [0.0, 0.0], 4).is_err());
    assert!(Brush::new([0.0, 0.0], 0.0, 1.0).is_err());
    assert!(ed.paint(&b, 99).is_err());
}

#[test]
fn chunk_lod_apron_mesh_counts_and_crack_cover() {
    let mut terrain = flat();
    let mut ed = TerrainEditor::new(terrain.clone());
    let b = Brush::new([32.0, 32.0], 20.0, 6.0).unwrap();
    ed.sculpt(&b, SculptMode::Raise).unwrap();
    terrain = ed.terrain.clone();
    assert_eq!(chunk_grid(&terrain, 32), (2, 2));
    assert_eq!(lod_for_distance(10.0, 50.0, 4), 0);
    assert_eq!(lod_for_distance(120.0, 50.0, 4), 1);
    assert_eq!(lod_for_distance(10_000.0, 50.0, 4), 4);

    let lod0 = build_chunk_mesh(&terrain, ChunkCoord { x: 0, z: 0 }, 32, 0, 2.0).unwrap();
    assert_eq!(lod0.surface_vertex_count, 33 * 33);
    // Apron ring: border loop length 4*32, dropped exactly 2.
    assert_eq!(lod0.positions.len(), 33 * 33 + 128);
    let apron_min_y = lod0.positions[lod0.surface_vertex_count..]
        .iter()
        .map(|p| p[1])
        .fold(f32::INFINITY, f32::min);
    let surface_border_min_y = lod0.positions[..33]
        .iter()
        .map(|p| p[1])
        .fold(f32::INFINITY, f32::min);
    assert!(apron_min_y <= surface_border_min_y - 1.9);
    assert!(lod0
        .indices
        .iter()
        .all(|&i| (i as usize) < lod0.positions.len()));
    // Splat weights sum to ~1 on surface vertices.
    assert!(lod0.splat[..lod0.surface_vertex_count]
        .iter()
        .all(|s| (s.iter().sum::<f32>() - 1.0).abs() < 1e-4));

    let lod2 = build_chunk_mesh(&terrain, ChunkCoord { x: 1, z: 1 }, 32, 2, 2.0).unwrap();
    assert_eq!(lod2.surface_vertex_count, 9 * 9);
    assert!(lod2.triangle_count() < lod0.triangle_count() / 8);
    // Shared border heights agree between neighbouring chunks.
    let right_edge_lod0: Vec<f32> = (0..33).map(|r| lod0.positions[r * 33 + 32][1]).collect();
    let left = build_chunk_mesh(&terrain, ChunkCoord { x: 1, z: 0 }, 32, 0, 0.0).unwrap();
    for r in 0..33 {
        assert_eq!(right_edge_lod0[r], left.positions[r * 33][1]);
    }
    assert!(build_chunk_mesh(&terrain, ChunkCoord { x: 9, z: 0 }, 32, 0, 1.0).is_err());
    assert!(build_chunk_mesh(&terrain, ChunkCoord { x: 0, z: 0 }, 30, 2, 1.0).is_err());
}

#[test]
fn grass_region_deterministic_filtered_by_paint_and_slope() {
    let mut ed = TerrainEditor::new(flat());
    // Paint layer 1 over the west half only.
    let b = Brush {
        falloff: Falloff::Constant,
        ..Brush::new([16.0, 32.0], 17.0, 1.0).unwrap()
    };
    ed.paint(&b, 1).unwrap();
    let region = GrassRegion {
        rect: [0.0, 0.0, 64.0, 64.0],
        density: 0.5,
        paint_layer: Some(1),
        min_paint_weight: 0.9,
        min_spacing: 1.0,
        ..GrassRegion::default()
    };
    let a = scatter_grass(&ed.terrain, &region).unwrap();
    let b2 = scatter_grass(&ed.terrain, &region).unwrap();
    assert_eq!(a, b2, "deterministic");
    assert!(!a.is_empty());
    assert!(a.iter().all(|g| g.position[0] < 34.0), "paint filter");
    for i in 0..a.len() {
        for j in i + 1..a.len() {
            let dx = a[i].position[0] - a[j].position[0];
            let dz = a[i].position[2] - a[j].position[2];
            assert!(dx * dx + dz * dz >= 0.99, "spacing");
        }
    }
    // Steep sculpt removes grass via slope filter.
    let steep = Brush::new([16.0, 32.0], 6.0, 30.0).unwrap();
    ed.sculpt(&steep, SculptMode::Raise).unwrap();
    let c = scatter_grass(&ed.terrain, &region).unwrap();
    assert!(c.len() < a.len());
    let capped = GrassRegion {
        max_instances: 10,
        paint_layer: None,
        min_spacing: 0.0,
        ..region.clone()
    };
    assert_eq!(scatter_grass(&ed.terrain, &capped).unwrap().len(), 10);
}
