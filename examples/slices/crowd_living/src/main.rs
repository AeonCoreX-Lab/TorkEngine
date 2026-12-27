mod living;
mod stress;

fn main() {
    let r = living::run();
    assert_eq!(r.paths_complete, r.agents, "every initial nav path complete");
    assert!(r.replans > 0, "door closure forced replans");
    assert!(
        r.arrived as f32 >= 0.95 * r.agents as f32,
        "arrived {}/{}",
        r.arrived, r.agents
    );
    assert!(r.min_gap_m > -0.35, "no deep interpenetration, min gap {}", r.min_gap_m);
    println!(
        "crowd_living: agents={} arrived={} sim_time={:.1}s replans={} min_gap={:.3} m",
        r.agents, r.arrived, r.sim_seconds, r.replans, r.min_gap_m
    );

    let s = stress::run();
    assert_eq!(s.agents, 10_000);
    assert!(s.mean_displacement_m > 0.5, "crowd actually moved {}", s.mean_displacement_m);
    println!(
        "crowd_stress: agents={} steps={} ms_per_step={:.2} (4 threads, this machine) \
         mean_displacement={:.2} m",
        s.agents, s.steps, s.ms_per_step, s.mean_displacement_m
    );
    println!("PASS crowd_living");
}
