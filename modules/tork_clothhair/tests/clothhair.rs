use tork_clothhair::{preset, Capsule, Chain, ChainConfig, Vec3};

const DT: f32 = 1.0 / 60.0;

fn run(chain: &mut Chain, steps: usize, root: Vec3, wind: Vec3, colliders: &[Capsule]) {
    for _ in 0..steps {
        chain.step(DT, root, wind, colliders);
    }
}

#[test]
fn chain_hangs_straight_down_at_rest() {
    let root = Vec3::new(0.0, 2.0, 0.0);
    let mut chain = Chain::new(root, 6, preset::hair());
    run(&mut chain, 240, root, Vec3::ZERO, &[]);
    let tip = chain.tip();
    assert!(tip.x.abs() < 0.01, "tip drifted sideways: {tip:?}");
    assert!(tip.y < root.y - 0.25, "tip should hang below root: {tip:?}");
    assert!(chain.max_stretch() < 0.05, "stretch {}", chain.max_stretch());
}

#[test]
fn root_stays_pinned_to_anchor() {
    let mut chain = Chain::new(Vec3::ZERO, 5, preset::robe());
    let anchor = Vec3::new(1.0, 3.0, -2.0);
    run(&mut chain, 60, anchor, Vec3::new(5.0, 0.0, 0.0), &[]);
    assert_eq!(chain.positions()[0], anchor);
}

#[test]
fn stiff_chain_stretches_less_than_soft_chain() {
    // Same chain, same load; only stiffness differs. With few
    // iterations the soft chain visibly stretches under gravity.
    let root = Vec3::new(0.0, 2.0, 0.0);
    let base = ChainConfig { iterations: 1, ..preset::robe() };
    let mut soft = Chain::new(root, 8, ChainConfig { stiffness: 0.15, ..base });
    let mut stiff = Chain::new(root, 8, ChainConfig { stiffness: 1.0, ..base });
    // Start both horizontal so gravity loads every segment.
    for chain in [&mut soft, &mut stiff] {
        chain.teleport(Vec3::ZERO);
    }
    run(&mut soft, 90, root, Vec3::ZERO, &[]);
    run(&mut stiff, 90, root, Vec3::ZERO, &[]);
    assert!(
        stiff.max_stretch() < soft.max_stretch(),
        "stiff {} vs soft {}",
        stiff.max_stretch(),
        soft.max_stretch()
    );
}

#[test]
fn capsule_pushes_particles_out() {
    // Torso capsule straight through where the chain wants to hang.
    let root = Vec3::new(0.0, 2.0, 0.0);
    let torso = Capsule::new(Vec3::new(0.0, 2.0, 0.0), Vec3::new(0.0, 0.8, 0.0), 0.25);
    let mut chain = Chain::new(root, 7, preset::robe());
    run(&mut chain, 240, root, Vec3::ZERO, &[torso]);
    for (i, p) in chain.positions().iter().enumerate().skip(1) {
        let d = torso.signed_distance(*p);
        assert!(d >= -0.02, "particle {i} inside capsule by {}", -d);
    }
}

#[test]
fn capsule_push_out_unit_behaviour() {
    let cap = Capsule::sphere(Vec3::ZERO, 0.5);
    // Inside: pushed to the surface.
    let pushed = cap.push_out(Vec3::new(0.2, 0.0, 0.0), 0.0).expect("inside");
    assert!((pushed.length() - 0.5).abs() < 1e-5);
    // Outside: untouched.
    assert!(cap.push_out(Vec3::new(2.0, 0.0, 0.0), 0.0).is_none());
    // Exactly on the axis: deterministic fallback, no NaN.
    let centre = cap.push_out(Vec3::ZERO, 0.0).expect("centre is inside");
    assert!(centre.y.is_finite() && (centre.length() - 0.5).abs() < 1e-5);
}

#[test]
fn wind_deflects_robe_more_than_braid() {
    let root = Vec3::new(0.0, 2.0, 0.0);
    let wind = Vec3::new(8.0, 0.0, 0.0);
    let mut robe = Chain::new(root, 6, preset::robe());
    let mut braid = Chain::new(root, 6, preset::braid());
    run(&mut robe, 240, root, wind, &[]);
    run(&mut braid, 240, root, wind, &[]);
    assert!(robe.tip().x > 0.1, "robe should blow sideways: {:?}", robe.tip());
    assert!(
        robe.tip().x > braid.tip().x + 0.05,
        "robe {} vs braid {}",
        robe.tip().x,
        braid.tip().x
    );
}

#[test]
fn damping_settles_swing() {
    // Displace both chains sideways, release, and compare how much
    // the tip still moves late in the run.
    let root = Vec3::new(0.0, 2.0, 0.0);
    let make = |damping: f32| {
        let cfg = ChainConfig { damping, ..preset::hair() };
        let positions: Vec<Vec3> = (0..6)
            .map(|i| root + Vec3::new(cfg.segment_length * i as f32, 0.0, 0.0))
            .collect();
        Chain::from_positions(positions, cfg)
    };
    let mut lively = make(0.995);
    let mut damped = make(0.80);
    run(&mut lively, 300, root, Vec3::ZERO, &[]);
    run(&mut damped, 300, root, Vec3::ZERO, &[]);
    let lively_before = lively.tip();
    let damped_before = damped.tip();
    run(&mut lively, 30, root, Vec3::ZERO, &[]);
    run(&mut damped, 30, root, Vec3::ZERO, &[]);
    let lively_move = lively.tip().distance(lively_before);
    let damped_move = damped.tip().distance(damped_before);
    assert!(
        damped_move < lively_move,
        "damped moved {damped_move}, lively moved {lively_move}"
    );
    assert!(damped_move < 0.01, "damped chain should be settled: {damped_move}");
}

#[test]
fn moving_anchor_drags_chain_along() {
    let mut chain = Chain::new(Vec3::new(0.0, 2.0, 0.0), 6, preset::hair());
    run(&mut chain, 120, Vec3::new(0.0, 2.0, 0.0), Vec3::ZERO, &[]);
    // Anchor runs +X for a second.
    let mut anchor = Vec3::new(0.0, 2.0, 0.0);
    for _ in 0..60 {
        anchor.x += 3.0 * DT;
        chain.step(DT, anchor, Vec3::ZERO, &[]);
    }
    // Tip trails behind the anchor but has followed it most of the way.
    assert!(chain.tip().x > 1.5, "tip did not follow: {:?}", chain.tip());
    assert!(chain.tip().x < anchor.x, "tip should trail: {:?}", chain.tip());
}

#[test]
fn presets_are_distinct() {
    let robe = preset::robe();
    let hair = preset::hair();
    let braid = preset::braid();
    assert!(robe.segment_length > hair.segment_length);
    assert!(robe.wind_factor > hair.wind_factor);
    assert!(hair.stiffness > robe.stiffness);
    assert!(braid.damping < hair.damping);
    assert!(braid.wind_factor < hair.wind_factor);
}
