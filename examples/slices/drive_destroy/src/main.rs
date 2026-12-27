mod scenario;

fn main() {
    let r = scenario::run();
    // Self-test assertions (the harness fails loudly, never silently).
    assert!(r.top_speed_m_s > 20.0, "top speed {}", r.top_speed_m_s);
    assert!(r.distance_m > 60.0, "distance {}", r.distance_m);
    assert!(r.heading_change_rad > 0.15, "steered, heading {}", r.heading_change_rad);
    assert!(r.track_depth_m < -0.01, "track depressed, depth {}", r.track_depth_m);
    assert!(r.track_darkening > 0.05, "track darkened {}", r.track_darkening);
    assert!(r.chunks >= 40, "fracture chunks {}", r.chunks);
    // Voronoi cells tile the 4x2x0.6 = 4.8 m3 barrier.
    assert!((r.chunk_volume_m3 - 4.8).abs() < 0.25, "chunk volume {}", r.chunk_volume_m3);
    assert!(r.bonds_broken > 0, "impact broke bonds");
    assert!(r.bodies_after > r.bodies_before, "barrier split: {} -> {}", r.bodies_before, r.bodies_after);

    // Determinism: a second run must be bit-identical.
    let r2 = scenario::run();
    assert_eq!(r.final_pos_bits, r2.final_pos_bits, "deterministic final position");
    assert_eq!(r.bonds_broken, r2.bonds_broken, "deterministic fracture damage");

    println!(
        "drive_destroy: top_speed={:.1} m/s distance={:.1} m heading={:.2} rad \
         track_depth={:.3} m darkening={:.2} chunks={} volume={:.2} m3 \
         bonds={} broken={} bodies={}->{}",
        r.top_speed_m_s, r.distance_m, r.heading_change_rad,
        r.track_depth_m, r.track_darkening, r.chunks, r.chunk_volume_m3,
        r.bonds, r.bonds_broken, r.bodies_before, r.bodies_after,
    );
    println!("PASS drive_destroy");
}
