use tork_stream::{ChunkCoord, ChunkState, StreamConfig, StreamEvent, Streamer};

fn config() -> StreamConfig {
    StreamConfig { chunk_size: 64.0, lod_radii: vec![1, 2], hysteresis: 1, budget_per_update: 4 }
}

#[test]
fn loads_rings_with_lod_and_budget() {
    let mut s = Streamer::new(config());
    let events = s.update(0.0, 0.0);
    // Budget caps events per update.
    assert!(events.len() <= 4);
    assert!(events.iter().all(|e| matches!(e, StreamEvent::Load { .. })));
    // Nearest first: center chunk loads in the first batch.
    assert!(events.iter().any(|e| matches!(e,
        StreamEvent::Load { coord, lod: 0 } if *coord == ChunkCoord { x: 0, z: 0 })));
    s.flush(0.0, 0.0);
    // (2*2+1)^2 = 25 chunks within radius 2.
    assert_eq!(s.loaded_count(), 25);
    assert_eq!(s.state(ChunkCoord { x: 0, z: 0 }), Some(ChunkState::Loaded(0)));
    assert_eq!(s.state(ChunkCoord { x: 2, z: 2 }), Some(ChunkState::Loaded(1)));
}

#[test]
fn move_unloads_far_and_changes_lod() {
    let mut s = Streamer::new(config());
    s.flush(0.0, 0.0);
    // Teleport 10 chunks east.
    let events = s.flush(64.0 * 10.0, 0.0);
    assert!(events.iter().any(|e| matches!(e, StreamEvent::Unload { .. })));
    assert_eq!(s.state(ChunkCoord { x: 0, z: 0 }), None);
    assert_eq!(s.loaded_count(), 25);
    // Small move: LOD of edge chunks changes, no thrash unload inside hysteresis.
    let events = s.flush(64.0 * 11.0, 0.0);
    assert!(events.iter().any(|e| matches!(e, StreamEvent::LodChanged { .. })));
}

#[test]
fn hysteresis_prevents_border_thrash() {
    let mut s = Streamer::new(config());
    s.flush(0.0, 0.0);
    // Move one chunk: chunks at x=-2 are distance 3 = outer+hysteresis, kept.
    s.flush(64.0, 0.0);
    assert!(s.state(ChunkCoord { x: -2, z: 0 }).is_some());
    // Move another: distance 4 > keep radius, unloaded.
    s.flush(128.0, 0.0);
    assert_eq!(s.state(ChunkCoord { x: -2, z: 0 }), None);
}
