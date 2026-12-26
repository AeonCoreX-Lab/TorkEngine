use std::time::Instant;
use tork_stream::{StreamConfig, Streamer};
fn main() {
    // Large world: LOD rings 4/8/16/32 chunks of 64m.
    let mut s = Streamer::new(StreamConfig {
        chunk_size: 64.0,
        lod_radii: vec![4, 8, 16, 32],
        hysteresis: 2,
        budget_per_update: 16,
    });
    let start = Instant::now();
    let events = s.flush(0.0, 0.0);
    let load_ms = start.elapsed().as_secs_f64() * 1000.0;
    // Walk east 100 frames, budgeted updates.
    let start = Instant::now();
    let mut total = 0;
    for i in 0..100 {
        total += s.update(i as f32 * 32.0, 0.0).len();
    }
    let walk_ms = start.elapsed().as_secs_f64() * 1000.0;
    println!(
        "BENCH initial_events={} loaded={} flush_ms={:.2} walk100_ms={:.2} walk_events={}",
        events.len(), s.loaded_count(), load_ms, walk_ms, total
    );
    println!("BENCH_OK");
}
