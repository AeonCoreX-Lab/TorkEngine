use std::time::Instant;
use tork_procgen::{Noise, Tile, Wfc};
fn main() {
    let tiles = vec![
        Tile { name: "grass", sockets: [0, 0, 0, 0], weight: 4.0 },
        Tile { name: "path_h", sockets: [0, 1, 0, 1], weight: 1.0 },
        Tile { name: "path_v", sockets: [1, 0, 1, 0], weight: 1.0 },
        Tile { name: "cross", sockets: [1, 1, 1, 1], weight: 0.5 },
        Tile { name: "corner", sockets: [0, 1, 1, 0], weight: 1.0 },
        Tile { name: "corner2", sockets: [1, 0, 0, 1], weight: 1.0 },
    ];
    let start = Instant::now();
    let mut wfc = Wfc::new(64, 64, tiles);
    let solution = wfc.solve(1, 50).expect("solve");
    let wfc_ms = start.elapsed().as_secs_f64() * 1000.0;
    assert!(wfc.verify(&solution));
    let start = Instant::now();
    let map = Noise::new(5).heightmap(512, 512);
    let noise_ms = start.elapsed().as_secs_f64() * 1000.0;
    println!("BENCH wfc_64x64_ms={:.2} noise_512x512_ms={:.2} cells={}",
        wfc_ms, noise_ms, map.len());
    println!("BENCH_OK");
}
