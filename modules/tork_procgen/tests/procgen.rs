use tork_procgen::{Noise, Tile, Wfc};

fn tiles() -> Vec<Tile> {
    // Sockets: 0 = grass edge, 1 = path edge.
    vec![
        Tile { name: "grass", sockets: [0, 0, 0, 0], weight: 4.0 },
        Tile { name: "path_h", sockets: [0, 1, 0, 1], weight: 1.0 },
        Tile { name: "path_v", sockets: [1, 0, 1, 0], weight: 1.0 },
        Tile { name: "path_cross", sockets: [1, 1, 1, 1], weight: 0.5 },
        Tile { name: "path_corner", sockets: [0, 1, 1, 0], weight: 1.0 },
        Tile { name: "path_corner2", sockets: [1, 0, 0, 1], weight: 1.0 },
    ]
}

#[test]
fn wfc_solves_and_respects_sockets() {
    let mut wfc = Wfc::new(24, 24, tiles());
    let solution = wfc.solve(42, 50).expect("should solve");
    assert_eq!(solution.len(), 24 * 24);
    assert!(wfc.verify(&solution));
}

#[test]
fn wfc_deterministic_per_seed() {
    let a = Wfc::new(12, 12, tiles()).solve(7, 50).unwrap();
    let b = Wfc::new(12, 12, tiles()).solve(7, 50).unwrap();
    assert_eq!(a, b);
}

#[test]
fn noise_range_determinism_and_smoothness() {
    let noise = Noise::new(1234);
    let map = noise.heightmap(64, 64);
    assert!(map.iter().all(|v| (0.0..=1.0).contains(v)));
    assert_eq!(map, Noise::new(1234).heightmap(64, 64));
    assert_ne!(map, Noise::new(99).heightmap(64, 64));
    // Neighbouring samples are close (smooth field, not white noise).
    let max_jump = map.windows(2).map(|w| (w[0] - w[1]).abs())
        .fold(0.0f32, f32::max);
    assert!(max_jump < 0.2, "jump {max_jump}");
}
