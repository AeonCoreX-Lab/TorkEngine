mod match_sim;

fn main() {
    let r = match_sim::run();
    // 5 simulated seconds at 128 Hz.
    assert!((635..=645).contains(&r.ticks), "128-tick clock produced {} ticks", r.ticks);
    assert!(r.inputs_received >= 250, "unreliable inputs received {}", r.inputs_received);
    assert!(r.verdict_hit, "lag-compensated shot hit");
    assert!(
        (70_000..=95_000).contains(&r.rewound_us),
        "rewound ~80 ms, got {} us",
        r.rewound_us
    );
    assert!(r.stale_rejected, "300 ms-old shot rejected by rewind cap");
    assert_eq!(r.visible_to_shooter, vec![2], "hidden player 3 culled, visible 2 sent");
    assert!(r.spray_deterministic, "seeded spray pattern reproducible");
    assert!(r.counter_strafe_accurate, "counter-strafe restores accuracy");
    println!(
        "tactical_netcode: ticks={} inputs={} hit=true rewound={}us stale_rejected=true \
         visible={:?} spray_deterministic=true counter_strafe_accurate=true",
        r.ticks, r.inputs_received, r.rewound_us, r.visible_to_shooter
    );
    println!("PASS tactical_netcode");
}
