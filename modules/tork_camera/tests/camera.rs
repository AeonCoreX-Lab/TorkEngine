use tork_camera::*;

fn approx(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() < eps
}

#[test]
fn spring_converges_without_overshoot_when_critically_damped() {
    let mut spring = SpringVec3::new(Vec3::ZERO, 6.0, 1.0);
    let target = Vec3::new(10.0, 0.0, 0.0);
    let mut max_x = 0.0f32;
    for _ in 0..240 {
        // 4 seconds at 60 Hz
        let v = spring.update(1.0 / 60.0, target);
        max_x = max_x.max(v.x);
    }
    assert!(approx(spring.value.x, 10.0, 0.01), "value {}", spring.value.x);
    assert!(max_x <= 10.0 + 1e-3, "overshot to {max_x}");
}

#[test]
fn underdamped_spring_overshoots_then_settles() {
    let mut spring = Spring::new(0.0, 8.0, 0.25);
    let mut max_v = 0.0f32;
    for _ in 0..600 {
        max_v = max_v.max(spring.update(1.0 / 60.0, 1.0));
    }
    assert!(max_v > 1.05, "expected overshoot, max {max_v}");
    assert!(approx(spring.value, 1.0, 0.01));
}

#[test]
fn collision_shortens_arm_against_wall_and_plane() {
    let settings = RigSettings { arm_length: 5.0, probe_radius: 0.3, ..RigSettings::default() };
    let mut rig = CameraRig::new(settings);
    // Wall behind the target: camera wants z = +5 (yaw 0), wall face at z=2.
    let wall = [Obstacle::Aabb(Aabb::new(
        Vec3::new(-5.0, 0.0, 2.0),
        Vec3::new(5.0, 5.0, 3.0),
    ))];
    let pose = rig.update(1.0 / 60.0, Vec3::ZERO, 0.0, 0.0, 0.0, &wall, 0.0);
    // Sphere surface stops at the wall: centre z <= 2 - 0.3.
    assert!(pose.position.z <= 1.7 + 1e-3, "z {}", pose.position.z);
    assert!(pose.arm_length < 5.0 && approx(pose.arm_length, 1.7, 0.05));

    // Same via an infinite plane z <= 2.
    let mut rig2 = CameraRig::new(settings);
    let plane = [Obstacle::Plane { normal: Vec3::new(0.0, 0.0, -1.0), distance: -2.0 }];
    let pose2 = rig2.update(1.0 / 60.0, Vec3::ZERO, 0.0, 0.0, 0.0, &plane, 0.0);
    assert!(approx(pose2.arm_length, 1.7, 0.05), "arm {}", pose2.arm_length);

    // No obstacles: full arm, camera behind target looking forward (-Z).
    let mut rig3 = CameraRig::new(settings);
    let pose3 = rig3.update(1.0 / 60.0, Vec3::ZERO, 0.0, 0.0, 0.0, &[], 0.0);
    assert!(approx(pose3.arm_length, 5.0, 1e-3));
    assert!(pose3.forward.z < -0.99);
}

#[test]
fn arm_recovers_smoothly_after_obstruction_clears() {
    let settings = RigSettings::default();
    let mut rig = CameraRig::new(settings);
    let wall = [Obstacle::Plane { normal: Vec3::new(0.0, 0.0, -1.0), distance: -2.0 }];
    let blocked = rig.update(1.0 / 60.0, Vec3::ZERO, 0.0, 0.0, 0.0, &wall, 0.0);
    assert!(blocked.arm_length < 2.0);
    // One clear frame: recovering but not snapped back to full length.
    let recovering = rig.update(1.0 / 60.0, Vec3::ZERO, 0.0, 0.0, 0.0, &[], 0.0);
    assert!(recovering.arm_length > blocked.arm_length);
    assert!(recovering.arm_length < settings.arm_length);
    let mut pose = recovering;
    for _ in 0..600 {
        pose = rig.update(1.0 / 60.0, Vec3::ZERO, 0.0, 0.0, 0.0, &[], 0.0);
    }
    assert!(approx(pose.arm_length, settings.arm_length, 0.01));
}

#[test]
fn trauma_decays_and_shake_is_bounded() {
    let mut shake = TraumaShake::new();
    shake.add_trauma(0.8);
    shake.add_trauma(0.8); // saturates at 1
    assert!(approx(shake.trauma, 1.0, 1e-6));
    for i in 0..1000 {
        let t = i as f32 * 0.01;
        let o = shake.offset(t);
        assert!(o.x.abs() <= shake.max_offset.x + 1e-6);
        assert!(o.y.abs() <= shake.max_offset.y + 1e-6);
        assert!(o.z.abs() <= shake.max_offset.z + 1e-6);
        let r = shake.rotation_offset(t);
        assert!(r.z.abs() <= shake.max_rotation.z + 1e-6);
    }
    // Amplitude is trauma squared: half trauma = quarter shake.
    shake.trauma = 0.5;
    assert!(approx(shake.amplitude(), 0.25, 1e-6));
    // Decays to exactly zero and stays there.
    for _ in 0..600 {
        shake.update(1.0 / 60.0);
    }
    assert_eq!(shake.trauma, 0.0);
    assert_eq!(shake.offset(3.7), Vec3::ZERO);
}

#[test]
fn fov_kick_grows_with_speed() {
    let settings = RigSettings::default();
    let mut rig = CameraRig::new(settings);
    let mut pose = rig.update(1.0 / 60.0, Vec3::ZERO, 0.0, 0.0, 0.0, &[], 0.0);
    assert!(approx(pose.fov_deg, settings.base_fov_deg, 0.5));
    for _ in 0..300 {
        pose = rig.update(1.0 / 60.0, Vec3::ZERO, 0.0, 0.0, settings.fov_kick_speed, &[], 0.0);
    }
    assert!(approx(pose.fov_deg, settings.base_fov_deg + settings.max_fov_kick_deg, 0.1));
}

#[test]
fn deterministic_same_inputs_same_pose() {
    let run = || {
        let mut rig = CameraRig::new(RigSettings::default());
        rig.add_trauma(0.7);
        let wall = [Obstacle::Aabb(Aabb::new(
            Vec3::new(-2.0, 0.0, 3.0),
            Vec3::new(2.0, 4.0, 4.0),
        ))];
        let mut poses = Vec::new();
        for i in 0..120 {
            let t = i as f32 / 60.0;
            poses.push(rig.update(
                1.0 / 60.0,
                Vec3::new(t, 0.0, 0.0),
                (t * 0.5).sin(),
                0.2,
                5.0,
                &wall,
                t,
            ));
        }
        poses
    };
    assert_eq!(run(), run());
}

#[test]
fn pivot_follows_moving_target_with_lag_then_catches_up() {
    let mut rig = CameraRig::new(RigSettings::default());
    rig.snap_to(Vec3::ZERO, 0.0, 0.0);
    // Target teleports 10 m; camera must travel, not snap.
    let first = rig.update(1.0 / 60.0, Vec3::new(10.0, 0.0, 0.0), 0.0, 0.0, 0.0, &[], 0.0);
    assert!(first.look_at.x < 5.0, "look_at snapped: {}", first.look_at.x);
    let mut pose = first;
    for _ in 0..600 {
        pose = rig.update(1.0 / 60.0, Vec3::new(10.0, 0.0, 0.0), 0.0, 0.0, 0.0, &[], 0.0);
    }
    assert!(approx(pose.look_at.x, 10.0, 0.05));
}
