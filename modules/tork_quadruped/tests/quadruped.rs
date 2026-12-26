use tork_quadruped::gait::foot_cycle;
use tork_quadruped::{
    avoid_obstacles, max_yaw_rate, min_turn_radius, two_bone_ik, FlatTerrain, Gait,
    Heightmap, Obstacle, Quadruped, QuadrupedConfig, FL, FR, RL, RR,
};

#[test]
fn gait_phase_patterns() {
    let trot = Gait::Trot.phase_offsets();
    assert_eq!(trot[FL], trot[RR], "diagonal pair together");
    assert_eq!(trot[FR], trot[RL]);
    assert_eq!((trot[FR] - trot[FL]).abs(), 0.5);
    let walk = Gait::Walk.phase_offsets();
    let mut sorted = walk;
    sorted.sort_by(|a, b| a.total_cmp(b));
    assert_eq!(sorted, [0.0, 0.25, 0.5, 0.75], "four distinct beats");
    assert!(Gait::Walk.duty_factor() > Gait::Trot.duty_factor());
    assert!(Gait::Trot.duty_factor() > Gait::Gallop.duty_factor());
    assert_eq!(Gait::for_speed(0.0), Gait::Idle);
    assert_eq!(Gait::for_speed(1.0), Gait::Walk);
    assert_eq!(Gait::for_speed(3.0), Gait::Trot);
    assert_eq!(Gait::for_speed(7.0), Gait::Gallop);
}

#[test]
fn foot_cycle_stance_and_swing() {
    // Trot duty 0.5: first half stance moving backward, no lift.
    let (start, lift, stance) = foot_cycle(0.0, 0.5);
    assert!(stance && lift == 0.0 && (start - 0.5).abs() < 1e-6);
    let (mid_stance, _, _) = foot_cycle(0.25, 0.5);
    assert!(mid_stance.abs() < 1e-6);
    let (swing_mid, lift, stance) = foot_cycle(0.75, 0.5);
    assert!(!stance && lift > 0.99 && swing_mid.abs() < 1e-6);
}

#[test]
fn two_bone_ik_reaches_and_clamps() {
    let hip = [0.0, 0.6, 0.0];
    let foot = [0.1, 0.0, 0.0];
    let sol = two_bone_ik(hip, foot, 0.34, 0.34, [-1.0, 0.0, 0.0]);
    assert!(!sol.clamped);
    let upper = dist(hip, sol.knee);
    let lower = dist(sol.knee, foot);
    assert!((upper - 0.34).abs() < 0.01, "upper {upper}");
    assert!((lower - 0.34).abs() < 0.01, "lower {lower}");
    assert!(sol.knee[0] < 0.05, "knee bends toward pole (backward)");
    assert!(sol.knee_angle_rad < std::f32::consts::PI);
    // Beyond reach: clamped, still finite.
    let far = two_bone_ik(hip, [5.0, 0.0, 0.0], 0.34, 0.34, [1.0, 0.0, 0.0]);
    assert!(far.clamped);
    assert!(far.knee.iter().all(|v| v.is_finite()));
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

#[test]
fn heightmap_bilinear() {
    // 2x2 grid, heights 0,2 / 4,6 over 10 m cells.
    let map = Heightmap::new(0.0, 0.0, 10.0, 2, 2, vec![0.0, 2.0, 4.0, 6.0]);
    use tork_quadruped::TerrainHeight;
    assert!((map.height_at(0.0, 0.0) - 0.0).abs() < 1e-6);
    assert!((map.height_at(10.0, 10.0) - 6.0).abs() < 1e-6);
    assert!((map.height_at(5.0, 5.0) - 3.0).abs() < 1e-6);
    assert!((map.height_at(100.0, 100.0) - 6.0).abs() < 1e-6, "clamped at edge");
}

#[test]
fn feet_plant_on_terrain_and_spine_fits_slope() {
    // Slope rising toward +x: height = 0.5 * x.
    let slope = |x: f32, _z: f32| 0.5 * x;
    let mut quad = Quadruped::new(QuadrupedConfig::default(), [0.0, 0.0], 0.0);
    let mut out = quad.step(1.0 / 60.0, [0.0, 0.0], &[], &slope);
    for _ in 0..120 {
        out = quad.step(1.0 / 60.0, [0.0, 0.0], &[], &slope);
    }
    // Facing +x uphill: pitch nose-up ~ atan(0.5).
    assert!(
        (out.pitch_rad - 0.5f32.atan()).abs() < 0.05,
        "pitch {} vs {}",
        out.pitch_rad,
        0.5f32.atan()
    );
    assert!(out.roll_rad.abs() < 0.02);
    // Idle feet exactly on terrain.
    for leg in &out.legs {
        assert!(leg.stance);
        assert!((leg.foot[1] - 0.5 * leg.foot[0]).abs() < 1e-4);
    }
    // Front feet higher than rear feet on the slope.
    assert!(out.legs[FL].foot[1] > out.legs[RL].foot[1]);
}

#[test]
fn moves_accelerates_and_gait_follows_speed() {
    let flat = FlatTerrain { height: 0.0 };
    let mut quad = Quadruped::new(QuadrupedConfig::default(), [0.0, 0.0], 0.0);
    let mut out = quad.step(1.0 / 60.0, [6.0, 0.0], &[], &flat);
    // Acceleration limited: cannot reach 6 m/s in one frame.
    assert!(out.speed_m_s < 0.2, "accel cap: {}", out.speed_m_s);
    for _ in 0..360 {
        out = quad.step(1.0 / 60.0, [6.0, 0.0], &[], &flat);
    }
    assert!(out.speed_m_s > 5.5, "speed {}", out.speed_m_s);
    assert_eq!(out.gait, Gait::Gallop);
    assert!(out.position[0] > 15.0, "travelled {}", out.position[0]);
    // Stance feet on ground, swing feet lifted (check over a cycle).
    let mut saw_lift = false;
    let mut saw_stance = false;
    for _ in 0..120 {
        let o = quad.step(1.0 / 60.0, [6.0, 0.0], &[], &flat);
        for leg in &o.legs {
            if leg.stance {
                saw_stance = true;
                assert!(leg.foot[1].abs() < 1e-4, "stance foot on ground");
            } else if leg.foot[1] > 0.05 {
                saw_lift = true;
            }
        }
    }
    assert!(saw_stance && saw_lift);
}

#[test]
fn momentum_turn_radius_grows_with_speed() {
    assert!(min_turn_radius(8.0, 0.7, 0.55) > min_turn_radius(1.0, 0.7, 0.55) * 2.0);
    let slow_yaw = max_yaw_rate(1.0, 0.7, 0.55, 2.2);
    let fast_yaw = max_yaw_rate(8.0, 0.7, 0.55, 2.2);
    assert!(fast_yaw < slow_yaw, "fast {fast_yaw} slow {slow_yaw}");
    assert_eq!(max_yaw_rate(0.0, 0.7, 0.55, 2.2), 2.2, "turn in place at rest");
}

#[test]
fn obstacle_avoidance_deflects_heading() {
    let obstacle = Obstacle { position: [4.0, 0.0], radius_m: 1.0 };
    // Heading straight at it: must deflect.
    let adjusted = avoid_obstacles([0.0, 0.0], 0.0, &[obstacle], 3.5, 0.35);
    assert!(adjusted.abs() > 0.15, "deflected {adjusted}");
    // Obstacle behind: no change.
    let behind = Obstacle { position: [-4.0, 0.0], radius_m: 1.0 };
    assert_eq!(avoid_obstacles([0.0, 0.0], 0.0, &[behind], 3.5, 0.35), 0.0);
    // Obstacle to the left: steer right (negative yaw here).
    let left_obs = Obstacle { position: [3.0, 0.8], radius_m: 0.8 };
    let adj = avoid_obstacles([0.0, 0.0], 0.0, &[left_obs], 3.5, 0.35);
    assert!(adj < 0.0, "steer away from left obstacle: {adj}");
}

#[test]
fn quadruped_avoids_obstacle_while_moving() {
    let flat = FlatTerrain { height: 0.0 };
    let mut quad = Quadruped::new(QuadrupedConfig::default(), [0.0, 0.0], 0.0);
    let obstacles = [Obstacle { position: [6.0, 0.0], radius_m: 1.2 }];
    let mut min_clearance = f32::INFINITY;
    for _ in 0..600 {
        let out = quad.step(1.0 / 60.0, [3.0, 0.0], &obstacles, &flat);
        let d = ((out.position[0] - 6.0).powi(2) + out.position[1].powi(2)).sqrt();
        min_clearance = min_clearance.min(d);
        if out.position[0] > 10.0 {
            break;
        }
    }
    assert!(
        min_clearance > 1.0,
        "kept clear of obstacle centre, min dist {min_clearance}"
    );
}

#[test]
fn deterministic_same_inputs() {
    let run = || {
        let slope = |x: f32, z: f32| 0.2 * x + 0.1 * z;
        let mut quad = Quadruped::new(QuadrupedConfig::default(), [0.0, 0.0], 0.3);
        let mut out = quad.step(1.0 / 60.0, [2.0, 1.0], &[], &slope);
        for _ in 0..300 {
            out = quad.step(1.0 / 60.0, [2.0, 1.0], &[], &slope);
        }
        (
            out.position[0].to_bits(),
            out.position[1].to_bits(),
            out.legs[FR].foot[1].to_bits(),
        )
    };
    assert_eq!(run(), run());
}
