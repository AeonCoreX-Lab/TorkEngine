//! Small timing bench: `cargo run --release --example bench`
use std::time::Instant;
use tork_nav::{NavMesh, ObstacleShape, PathOptions, Vec2};

fn main() {
    // 256×256 cells (65k), tile 32 -> 64 tiles. Serpentine walls.
    let mut mesh = NavMesh::new(256, 256, 1.0, Vec2::ZERO, 32);
    for (i, x) in [51usize, 102, 153, 204].iter().enumerate() {
        if i % 2 == 0 {
            mesh.set_base_blocked_rect((*x, 0), (*x, 200), true);
        } else {
            mesh.set_base_blocked_rect((*x, 55), (*x, 255), true);
        }
    }
    let t = Instant::now();
    let rebuilt = mesh.update_all();
    println!("initial wall build: {rebuilt} tiles in {:?}", t.elapsed());

    let start = Vec2::new(4.5, 128.5);
    let goal = Vec2::new(251.5, 128.5);
    let t = Instant::now();
    let mut cells = 0;
    for _ in 0..100 {
        let path = mesh.find_path(start, goal, PathOptions::default()).unwrap();
        cells = path.cells.len();
    }
    println!(
        "A* 256x256 serpentine x100: {:?} ({:?}/query, {cells} cells)",
        t.elapsed(),
        t.elapsed() / 100
    );

    // Dynamic obstacle: one tile rebuild.
    let t = Instant::now();
    let id = mesh.add_obstacle(ObstacleShape::circle(Vec2::new(80.5, 80.5), 6.0));
    let pending = mesh.pending_tiles();
    let rebuilt = mesh.update_all();
    println!(
        "add circle obstacle: {pending} dirty tiles, rebuilt {rebuilt} in {:?}",
        t.elapsed()
    );
    mesh.remove_obstacle(id);
    let t = Instant::now();
    mesh.update_all();
    println!("remove + rebuild: {:?}", t.elapsed());
    println!(
        "version {}, total rebuilds {}",
        mesh.version(),
        mesh.total_rebuilds()
    );
}
