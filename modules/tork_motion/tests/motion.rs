//! Motion matching tests: nearest search finds the expected
//! frame, trajectory drives clip choice, inertialisation is
//! continuous, normalisation/PCA behave, KD-tree agrees with
//! brute force, and the matcher transitions idle -> walk -> run.

use tork_motion::procedural::{joint, standard_clips, walk_clip};
use tork_motion::{
    desired_trajectory, DesiredMotion, FeatureWeights, Inertialiser, MatcherConfig,
    MotionDatabase, MotionMatcher, SearchMethod, Vec3,
};

fn database() -> MotionDatabase {
    MotionDatabase::from_clips(&standard_clips(), FeatureWeights::default())
}

#[test]
fn nearest_finds_expected_frame_for_exact_query() {
    let db = database();
    assert!(db.len() > 400, "frames={}", db.len());
    // Querying with a frame's own pose + its stored trajectory
    // must return that frame (cost ~0) by every exact method.
    for &index in &[0usize, 37, 150, 301, db.len() - 1] {
        let frame = db.frame(index).unwrap();
        for method in [SearchMethod::BruteForce, SearchMethod::KdTree] {
            let m = db.query(&frame.pose, &frame.trajectory, method).unwrap();
            assert_eq!(m.frame_index, index, "method {method:?} index {index}");
            assert!(m.cost < 1e-6, "cost={}", m.cost);
        }
    }
}

#[test]
fn kd_tree_agrees_with_brute_force_on_varied_queries() {
    let db = database();
    // Deterministic pseudo-random queries from perturbed frames.
    let mut state = 0x1234_5678u32;
    let mut next = move || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 9) as f32 / (1 << 23) as f32 - 0.5
    };
    for trial in 0..60 {
        let index = (trial * 37) % db.len();
        let frame = db.frame(index).unwrap();
        let mut pose = frame.pose.clone();
        for j in &mut pose.joints {
            j.position.x += next() * 0.1;
            j.position.z += next() * 0.1;
        }
        let traj: Vec<_> = frame
            .trajectory
            .iter()
            .map(|tp| {
                let mut tp = *tp;
                tp.position.x += next() * 0.4;
                tp.position.z += next() * 0.4;
                tp
            })
            .collect();
        let brute = db.query(&pose, &traj, SearchMethod::BruteForce).unwrap();
        let tree = db.query(&pose, &traj, SearchMethod::KdTree).unwrap();
        assert!(
            (brute.cost - tree.cost).abs() < 1e-4,
            "trial {trial}: brute {} ({}) vs tree {} ({})",
            brute.frame_index, brute.cost, tree.frame_index, tree.cost
        );
    }
}

#[test]
fn trajectory_matching_selects_clip_by_speed_and_turn() {
    let db = database();
    let idle = db.frame(0).unwrap().pose.clone(); // idle clip first

    let query_clip = |velocity: Vec3, desired_yaw: f32| -> String {
        let traj = desired_trajectory(
            idle.root_position,
            idle.yaw,
            velocity,
            desired_yaw,
            2.5,
            db.horizons(),
        );
        let m = db.query(&idle, &traj, SearchMethod::KdTree).unwrap();
        let frame = db.frame(m.frame_index).unwrap();
        db.clip_name(frame.clip_index).unwrap().to_string()
    };

    // Standing still -> idle; walking pace -> a walk clip;
    // running pace -> run; turning while walking -> turning walk.
    assert_eq!(query_clip(Vec3::ZERO, 0.0), "idle");
    let walk = query_clip(Vec3::new(0.0, 0.0, 1.4), 0.0);
    assert!(walk.starts_with("walk"), "walk query picked {walk}");
    assert_eq!(query_clip(Vec3::new(0.0, 0.0, 4.0), 0.0), "run");
    // Desired velocity curving left (+X while facing +Z) with a
    // leftward desired heading.
    let turn = query_clip(Vec3::new(0.8, 0.0, 1.0), 0.9);
    assert_eq!(turn, "walk_turn_left", "turn query picked {turn}");
    let turn_r = query_clip(Vec3::new(-0.8, 0.0, 1.0), -0.9);
    assert_eq!(turn_r, "walk_turn_right", "turn query picked {turn_r}");
}

#[test]
fn normalisation_gives_zero_mean_unit_variance() {
    // Unweighted check via a fresh database with unit weights:
    // normalised features should have mean ~0, std ~1 per dim
    // (except near-constant dims floored in the std).
    let unit = FeatureWeights {
        joint_position: 1.0,
        joint_velocity: 1.0,
        trajectory_position: 1.0,
        trajectory_direction: 1.0,
    };
    let db = MotionDatabase::from_clips(&standard_clips(), unit);
    let dim = db.layout().dimension();
    assert_eq!(dim, joint::COUNT * 6 + 4 * 4);
    for d in 0..dim {
        let values: Vec<f32> = (0..db.len()).map(|i| db.feature(i).unwrap()[d]).collect();
        let mean = values.iter().sum::<f32>() / values.len() as f32;
        let var = values.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>()
            / values.len() as f32;
        assert!(mean.abs() < 1e-3, "dim {d} mean {mean}");
        // Std is 1 unless the raw dimension was near-constant
        // (floored), in which case it is below 1, never above.
        assert!(var.sqrt() <= 1.001, "dim {d} std {}", var.sqrt());
        if db.normalisation().std_dev[d] > 0.31 {
            assert!((var.sqrt() - 1.0).abs() < 0.01, "dim {d} std {}", var.sqrt());
        }
    }
}

#[test]
fn inertialisation_blend_is_continuous_and_decays() {
    let clips = standard_clips();
    let from = clips[1].frames[10].clone(); // walk
    let to = clips[4].frames[40].clone(); // run
    let mut blend = Inertialiser::new(0.25);
    blend.transition(&from, &to);

    // At the switch instant the output is exactly the old pose.
    let first = blend.update(&to, 0.0);
    for (a, b) in first.joints.iter().zip(from.joints.iter()) {
        assert!(a.position.distance(b.position) < 1e-6);
    }
    assert!(first.root_position.distance(from.root_position) < 1e-6);

    // No pop between successive frames, offset decays to zero,
    // and the output converges onto the target.
    let mut prev = first;
    let mut max_step = 0.0f32;
    for _ in 0..60 {
        let pose = blend.update(&to, 1.0 / 60.0);
        for (a, b) in pose.joints.iter().zip(prev.joints.iter()) {
            max_step = max_step.max(a.position.distance(b.position));
        }
        prev = pose;
    }
    // Bounded by joint velocity differences over one frame:
    // continuous motion, no discontinuity pop.
    assert!(max_step < 0.09, "largest per-frame joint step {max_step}");
    assert!(!blend.is_active(), "blend should have decayed");
    for (a, b) in prev.joints.iter().zip(to.joints.iter()) {
        assert!(a.position.distance(b.position) < 1e-3);
    }
}

#[test]
fn learned_pca_projection_keeps_most_variance_and_searches() {
    let mut db = database();
    db.fit_projection(8);
    let projection = db.projection().unwrap();
    assert_eq!(projection.components.len(), 8);
    // Components orthonormal, variances descending.
    for (i, comp) in projection.components.iter().enumerate() {
        let len: f32 = comp.iter().map(|x| x * x).sum::<f32>().sqrt();
        assert!((len - 1.0).abs() < 1e-4, "component {i} len {len}");
        if i > 0 {
            assert!(projection.variances[i] <= projection.variances[i - 1] + 1e-6);
        }
    }
    // Reconstruction from 8 components is much closer than from
    // the mean alone, averaged over the database.
    let (mut err_proj, mut err_mean) = (0.0f32, 0.0f32);
    for i in (0..db.len()).step_by(7) {
        let feature = db.feature(i).unwrap();
        let recon = projection.reconstruct(&projection.project(feature));
        err_proj += feature
            .iter()
            .zip(recon.iter())
            .map(|(a, b)| (a - b) * (a - b))
            .sum::<f32>();
        err_mean += feature
            .iter()
            .zip(projection.mean.iter())
            .map(|(a, b)| (a - b) * (a - b))
            .sum::<f32>();
    }
    assert!(
        err_proj < err_mean * 0.35,
        "projection kept too little: {err_proj} vs mean {err_mean}"
    );

    // Projected search finds a running frame for a running query.
    let idle = db.frame(0).unwrap().pose.clone();
    let traj = desired_trajectory(
        idle.root_position,
        idle.yaw,
        Vec3::new(0.0, 0.0, 4.0),
        0.0,
        2.5,
        db.horizons(),
    );
    let m = db.query(&idle, &traj, SearchMethod::Projected).unwrap();
    let frame = db.frame(m.frame_index).unwrap();
    assert_eq!(db.clip_name(frame.clip_index), Some("run"));
}

#[test]
fn procedural_clips_have_expected_speeds_and_gaits() {
    let clips = standard_clips();
    let by_name = |name: &str| clips.iter().find(|c| c.name == name).unwrap();
    assert!(by_name("idle").mean_speed() < 0.01);
    assert!((by_name("walk").mean_speed() - 1.4).abs() < 0.01);
    assert!((by_name("run").mean_speed() - 4.0).abs() < 0.01);
    // Feet alternate: left foot ahead while right is behind at
    // some point in the walk, and feet lift off the ground.
    let walk = by_name("walk");
    let mut alternates = false;
    let mut lifts = false;
    for f in &walk.frames {
        let l = f.joints[joint::FOOT_LEFT].position;
        let r = f.joints[joint::FOOT_RIGHT].position;
        if l.z > 0.15 && r.z < -0.15 {
            alternates = true;
        }
        if l.y > -0.90 || r.y > -0.90 {
            lifts = true;
        }
    }
    assert!(alternates && lifts);
    // Turning clip actually turns.
    let turn = by_name("walk_turn_left");
    let yaw_span = turn.frames.last().unwrap().yaw - turn.frames.first().unwrap().yaw;
    assert!(yaw_span > 2.0, "yaw span {yaw_span}");
    // A standalone walk clip at a custom speed.
    assert!((walk_clip(2.0).mean_speed() - 2.0).abs() < 0.01);
}

#[test]
fn matcher_transitions_idle_walk_run_without_popping() {
    let db = database();
    let mut matcher = MotionMatcher::new(db, MatcherConfig::default());
    let dt = 1.0 / 60.0;

    let run_phase = |matcher: &mut MotionMatcher,
                     desired: DesiredMotion,
                     seconds: f32|
     -> (String, f32) {
        let mut prev: Option<tork_motion::Pose> = None;
        let mut max_step = 0.0f32;
        let steps = (seconds / dt) as usize;
        for _ in 0..steps {
            let pose = matcher.update(dt, desired);
            if let Some(p) = &prev {
                for (a, b) in pose.joints.iter().zip(p.joints.iter()) {
                    max_step = max_step.max(a.position.distance(b.position));
                }
            }
            prev = Some(pose);
        }
        (
            matcher.current_clip_name().unwrap_or("?").to_string(),
            max_step,
        )
    };

    let (clip, step) = run_phase(&mut matcher, DesiredMotion::still(0.0), 1.0);
    assert_eq!(clip, "idle");
    assert!(step < 0.05, "idle step {step}");

    let (clip, step) = run_phase(
        &mut matcher,
        DesiredMotion::moving(Vec3::new(0.0, 0.0, 1.4), 0.0),
        2.0,
    );
    assert!(clip.starts_with("walk"), "after walk desire: {clip}");
    assert!(step < 0.08, "walk transition step {step}");

    let (clip, step) = run_phase(
        &mut matcher,
        DesiredMotion::moving(Vec3::new(0.0, 0.0, 4.0), 0.0),
        2.0,
    );
    assert_eq!(clip, "run");
    assert!(step < 0.12, "run transition step {step}");
    assert!(matcher.switches() >= 2, "switches={}", matcher.switches());
}
