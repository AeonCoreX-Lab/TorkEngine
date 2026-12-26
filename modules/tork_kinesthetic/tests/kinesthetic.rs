use tork_kinesthetic::hitch::{apply_delta, encode_delta, HitchInterpolator, HitchRide};
use tork_kinesthetic::locomotion::{LocoConfig, LocoEvent, LocoInput, LocoState, Locomotion};
use tork_kinesthetic::mount::{solve_mount, AabbCover, MountKind, MountRequest};
use tork_kinesthetic::revive::{
    hand_targets, solve_two_bone, DragRevive, ReviveConfig, ReviveEvent, ReviveInput,
    ReviveState,
};
use tork_kinesthetic::{Quat, Transform, Vec3};

const DT: f32 = 1.0 / 60.0;

fn grabbed() -> DragRevive {
    let mut r = DragRevive::new(ReviveConfig::default());
    assert_eq!(r.start_grab(1.0), Some(ReviveEvent::GrabStarted));
    for _ in 0..60 {
        r.tick(DT, ReviveInput { separation: 1.0, ..Default::default() });
    }
    assert_eq!(r.state(), ReviveState::Dragging);
    r
}

#[test]
fn grab_requires_reach_and_idle() {
    let mut r = DragRevive::new(ReviveConfig::default());
    assert_eq!(r.start_grab(5.0), None, "too far");
    assert_eq!(r.start_grab(1.0), Some(ReviveEvent::GrabStarted));
    assert_eq!(r.start_grab(1.0), None, "already busy");
}

#[test]
fn drag_then_rooted_revive_completes() {
    let mut r = grabbed();
    assert!(r.speed_factor() < 0.5, "dragging is slow");
    let mut completed = false;
    for _ in 0..600 {
        let events = r.tick(
            DT,
            ReviveInput { wants_revive: true, separation: 1.0, ..Default::default() },
        );
        if events.contains(&ReviveEvent::Completed) {
            completed = true;
            break;
        }
    }
    assert!(completed);
    assert_eq!(r.state(), ReviveState::Completed);
    assert_eq!(r.progress(), 1.0);
}

#[test]
fn revive_progresses_at_half_rate_while_dragging() {
    let mut moving = grabbed();
    let mut rooted = grabbed();
    for _ in 0..120 {
        moving.tick(
            DT,
            ReviveInput { wants_revive: true, moving: true, separation: 1.0, ..Default::default() },
        );
        rooted.tick(
            DT,
            ReviveInput { wants_revive: true, separation: 1.0, ..Default::default() },
        );
    }
    assert!(moving.progress() > 0.15, "drag-revive makes progress");
    assert!(
        (rooted.progress() - moving.progress() * 2.0).abs() < 0.02,
        "rooted is twice as fast: {} vs {}",
        rooted.progress(),
        moving.progress()
    );
    assert_eq!(moving.state(), ReviveState::Dragging);
}

#[test]
fn heavy_damage_interrupts_and_halves_progress() {
    let mut r = grabbed();
    for _ in 0..120 {
        r.tick(DT, ReviveInput { wants_revive: true, separation: 1.0, ..Default::default() });
    }
    let before = r.progress();
    let events = r.tick(
        DT,
        ReviveInput {
            wants_revive: true,
            damage_taken: 40.0,
            separation: 1.0,
            ..Default::default()
        },
    );
    assert!(events.contains(&ReviveEvent::Interrupted));
    assert_eq!(r.state(), ReviveState::Interrupted);
    assert!((r.progress() - before * 0.5).abs() < 0.001);
    // Cooldown returns to dragging, not idle.
    for _ in 0..120 {
        r.tick(DT, ReviveInput { separation: 1.0, ..Default::default() });
    }
    assert_eq!(r.state(), ReviveState::Dragging);
}

#[test]
fn bleedout_fails_and_dragging_slows_it() {
    let cfg = ReviveConfig { bleedout_time: 4.0, ..Default::default() };
    let mut r = DragRevive::new(cfg);
    r.start_grab(1.0);
    // Grabbing drains at full rate; after 1s of grab+drag the
    // victim must still be alive (dragging halves the drain).
    let mut failed_at = None;
    for i in 0..600 {
        let events = r.tick(DT, ReviveInput { separation: 1.0, ..Default::default() });
        if events.contains(&ReviveEvent::Failed) {
            failed_at = Some(i as f32 * DT);
            break;
        }
    }
    let t = failed_at.expect("eventually bleeds out");
    assert!(t > 4.0, "dragging bought time beyond the raw budget: {t}");
    assert_eq!(r.state(), ReviveState::Failed);
}

#[test]
fn grip_lost_when_victim_snags() {
    let mut r = grabbed();
    let events = r.tick(
        DT,
        ReviveInput { separation: 10.0, ..Default::default() },
    );
    assert!(events.contains(&ReviveEvent::GripLost));
    assert_eq!(r.state(), ReviveState::Idle);
}

#[test]
fn hand_targets_grip_straps_and_flag_overstretch() {
    // Crouched rescuer chest ~1.0 m, dragged victim chest ~0.45 m.
    let rescuer = Transform::from_yaw(Vec3::new(0.0, 1.0, 0.0), 0.0);
    let near = hand_targets(&rescuer, Vec3::new(0.0, 0.45, -0.5));
    assert!(near.grip_valid);
    assert!((near.left_hand.x + 0.21).abs() < 0.001);
    assert!((near.right_hand.x - 0.21).abs() < 0.001);
    assert!(near.left_elbow_hint.x < near.left_hand.x, "elbows flare out");
    let far = hand_targets(&rescuer, Vec3::new(0.0, 0.5, -2.0));
    assert!(!far.grip_valid);
    assert!(far.stretch > 1.15);
}

#[test]
fn two_bone_ik_reaches_target_with_elbow_toward_pole() {
    let root = Vec3::new(0.0, 1.5, 0.0);
    let target = Vec3::new(0.25, 1.1, -0.35);
    let pole = Vec3::new(0.6, 0.6, 0.4);
    let elbow = solve_two_bone(root, target, 0.32, 0.30, pole);
    assert!((elbow.distance(root) - 0.32).abs() < 0.005, "upper bone length");
    assert!((elbow.distance(target) - 0.30).abs() < 0.005, "forearm length");
    // Elbow is on the pole side of the root->target axis.
    let axis = (target - root).normalized();
    let elbow_side = (elbow - root) - axis * (elbow - root).dot(axis);
    let pole_side = (pole - root) - axis * (pole - root).dot(axis);
    assert!(elbow_side.dot(pole_side) > 0.0);
    // Unreachable target: full extension toward it, no NaN.
    let far = solve_two_bone(root, Vec3::new(0.0, 1.5, -5.0), 0.32, 0.30, pole);
    assert!(far.x.is_finite() && far.y.is_finite() && far.z.is_finite());
    assert!((far.distance(root) - 0.32).abs() < 0.005);
}

#[test]
fn mount_on_chest_high_ledge() {
    let mut cover = AabbCover::default();
    // Ledge top at y=1.05, in front (aim -Z), eye at 1.6.
    cover.add_box(Vec3::new(0.0, 0.525, -1.2), Vec3::new(3.0, 1.05, 1.2));
    let req = MountRequest::new(Vec3::new(0.0, 1.6, 0.0), Vec3::new(0.0, 0.0, -1.0));
    let sol = solve_mount(&cover, &req).expect("ledge mount");
    assert_eq!(sol.kind, MountKind::Rested);
    assert!((sol.mount_point.y - 1.05).abs() < 0.01);
    assert!(sol.stability > 0.7, "near-ideal ledge: {}", sol.stability);
    assert!(sol.recoil_factor < 0.6);
    assert!(sol.yaw_arc_deg >= 40.0);
}

#[test]
fn mount_low_ledge_is_bipod_and_open_ground_is_none() {
    let mut cover = AabbCover::default();
    cover.add_box(Vec3::new(0.0, 0.2, -1.2), Vec3::new(3.0, 0.4, 1.2));
    let req = MountRequest::new(Vec3::new(0.0, 1.6, 0.0), Vec3::new(0.0, 0.0, -1.0));
    let sol = solve_mount(&cover, &req).expect("low ledge mount");
    assert_eq!(sol.kind, MountKind::Bipod);

    let empty = AabbCover::default();
    assert_eq!(solve_mount(&empty, &req), None);
}

#[test]
fn mount_wall_edge_fallback_and_wall_in_face_rejected() {
    // Tall wall whose right edge is at x=0; soldier at x=0.15
    // aims past the edge, weapon braced on the corner.
    let mut cover = AabbCover::default();
    cover.add_box(Vec3::new(-0.7, 2.0, -1.3), Vec3::new(1.4, 4.0, 1.0));
    let req = MountRequest::new(Vec3::new(0.15, 1.6, 0.0), Vec3::new(0.0, 0.0, -1.0));
    let sol = solve_mount(&cover, &req).expect("wall-edge mount");
    assert_eq!(sol.kind, MountKind::Rested);
    assert!(sol.stability < 0.7, "wall mount is worse than a ledge");

    // Face-planted into a tall wall: no mount.
    let mut wall = AabbCover::default();
    wall.add_box(Vec3::new(0.0, 2.0, -0.75), Vec3::new(4.0, 4.0, 0.5));
    let req = MountRequest::new(Vec3::new(0.0, 1.6, 0.0), Vec3::new(0.0, 0.0, -1.0));
    assert_eq!(solve_mount(&wall, &req), None);
}

#[test]
fn crouch_sprint_is_low_fast_and_drains() {
    let mut loco = Locomotion::new(LocoConfig::default());
    let input = LocoInput {
        moving: true,
        want_crouch: true,
        want_sprint: true,
        move_dir: Vec3::new(0.0, 0.0, -1.0),
        ..Default::default()
    };
    loco.tick(DT, input);
    assert_eq!(loco.state(), LocoState::CrouchSprinting);
    assert!(loco.speed() > LocoConfig::default().walk_speed, "faster than walking");
    assert!(loco.speed() < LocoConfig::default().sprint_speed);
    assert!(loco.capsule_height() < 1.4, "low profile");
    let stamina = loco.stamina();
    for _ in 0..60 {
        loco.tick(DT, input);
    }
    assert!(loco.stamina() < stamina, "crouch-sprint drains stamina");
}

#[test]
fn combat_roll_locks_direction_and_has_evasion_window() {
    let mut loco = Locomotion::new(LocoConfig::default());
    let events = loco.tick(
        DT,
        LocoInput {
            moving: true,
            roll_pressed: true,
            move_dir: Vec3::new(1.0, 0.0, 0.0),
            ..Default::default()
        },
    );
    assert!(events.contains(&LocoEvent::RollStarted));
    assert_eq!(loco.state(), LocoState::Rolling);
    assert!(!loco.can_fire());
    assert_eq!(loco.damage_factor(), 1.0, "launch frames vulnerable");
    // Try to steer mid-roll: direction stays locked.
    for _ in 0..15 {
        loco.tick(
            DT,
            LocoInput {
                moving: true,
                move_dir: Vec3::new(0.0, 0.0, -1.0),
                ..Default::default()
            },
        );
    }
    assert_eq!(loco.roll_direction(), Vec3::new(1.0, 0.0, 0.0));
    assert_eq!(loco.damage_factor(), 0.25, "mid-roll evasion window");
    // Roll ends into crouch when crouch is held.
    let mut ended = false;
    for _ in 0..60 {
        let events = loco.tick(
            DT,
            LocoInput { moving: true, want_crouch: true, ..Default::default() },
        );
        if events.contains(&LocoEvent::RollEnded) {
            ended = true;
            break;
        }
    }
    assert!(ended);
    assert_eq!(loco.state(), LocoState::Crouching);
}

#[test]
fn roll_needs_stamina_and_exhaustion_has_hysteresis() {
    let mut loco = Locomotion::new(LocoConfig::default());
    let sprint = LocoInput {
        moving: true,
        want_sprint: true,
        move_dir: Vec3::new(0.0, 0.0, -1.0),
        ..Default::default()
    };
    let mut exhausted = false;
    for _ in 0..60 * 20 {
        if loco.tick(DT, sprint).contains(&LocoEvent::Exhausted) {
            exhausted = true;
            break;
        }
    }
    assert!(exhausted);
    assert!(loco.is_exhausted());
    // Cannot sprint again immediately at a sliver of stamina.
    loco.tick(DT, LocoInput::default());
    loco.tick(DT, sprint);
    assert_ne!(loco.state(), LocoState::Sprinting);
    // Recover past the threshold, then sprint works.
    for _ in 0..60 * 3 {
        loco.tick(DT, LocoInput::default());
    }
    assert!(!loco.is_exhausted());
    loco.tick(DT, sprint);
    assert_eq!(loco.state(), LocoState::Sprinting);
}

#[test]
fn hitch_rider_inherits_vehicle_motion_exactly() {
    let vehicle = Transform::from_yaw(Vec3::new(10.0, 0.0, 5.0), 0.0);
    let ride = HitchRide::attach(7, 2, &vehicle, Vec3::new(11.0, 1.2, 4.0), 0.3);
    // Vehicle drives off and turns 90 degrees.
    let moved = Transform::from_yaw(
        Vec3::new(110.0, 0.0, -40.0),
        std::f32::consts::FRAC_PI_2,
    );
    let world = ride.world_transform(&moved);
    // Local offset was (+1, 1.2, -1); yaw +90deg rotates it to
    // (-1, 1.2, -1) in world (rotated_yaw convention).
    let expected = Vec3::new(1.0, 1.2, -1.0).rotated_yaw(std::f32::consts::FRAC_PI_2)
        + moved.position;
    assert!(world.position.distance(expected) < 0.001, "{:?} vs {:?}", world.position, expected);
    assert!((ride.world_yaw(&moved) - (std::f32::consts::FRAC_PI_2 + 0.3)).abs() < 0.001);
}

#[test]
fn hitch_detach_keeps_vehicle_velocity() {
    let vehicle = Transform::from_yaw(Vec3::new(0.0, 2.0, 0.0), 0.0);
    let mut ride = HitchRide::attach_at_seat(7, 0, Vec3::new(0.0, 1.0, -2.0), 0.0);
    let (world, velocity) = ride.detach(
        &vehicle,
        Vec3::new(12.0, 0.0, 0.0),
        Vec3::new(0.0, 3.0, 0.0),
    );
    assert!(!ride.attached);
    assert_eq!(world.position, Vec3::new(0.0, 3.0, -2.0));
    assert_eq!(velocity, Vec3::new(12.0, 3.0, 0.0));
}

#[test]
fn hitch_shuffle_clamps_to_seat_radius() {
    let mut ride = HitchRide::attach_at_seat(7, 0, Vec3::ZERO, 0.0);
    ride.shuffle(Vec3::new(5.0, 0.0, 0.0), Vec3::ZERO, 0.8);
    assert!((ride.local_pos.length() - 0.8).abs() < 0.001);
}

#[test]
fn snapshot_delta_roundtrip_within_quantisation() {
    let base = HitchRide::attach_at_seat(7, 1, Vec3::new(0.123, 1.05, -2.0), 0.40).snapshot(100);
    let current =
        HitchRide::attach_at_seat(7, 2, Vec3::new(0.456, 1.05, -1.78), 0.55).snapshot(104);
    let delta = encode_delta(&base, &current).expect("same vehicle");
    assert_eq!(delta.seat, Some(2));
    let rebuilt = apply_delta(&base, &delta);
    assert_eq!(rebuilt.tick, 104);
    assert_eq!(rebuilt.seat, 2);
    assert!(rebuilt.local_pos.distance(current.local_pos) < 0.01, "cm quantisation");
    assert!((rebuilt.local_yaw - current.local_yaw).abs() < 0.002);

    // Vehicle change cannot delta; needs a full snapshot.
    let other = HitchRide::attach_at_seat(9, 0, Vec3::ZERO, 0.0).snapshot(105);
    assert_eq!(encode_delta(&base, &other), None);
}

#[test]
fn interpolation_composes_with_current_vehicle() {
    let prev = HitchRide::attach_at_seat(7, 0, Vec3::new(0.0, 1.0, 0.0), 0.0).snapshot(10);
    let next = HitchRide::attach_at_seat(7, 0, Vec3::new(1.0, 1.0, 0.0), 0.0).snapshot(12);
    let interp = HitchInterpolator::new(prev, next);
    // Vehicle has moved far since the snapshots; rider follows
    // the hull now, with only the local shuffle interpolated.
    let vehicle_now = Transform::from_yaw(Vec3::new(500.0, 0.0, 500.0), 0.0);
    let pose = interp.world_pose(0.5, &vehicle_now);
    assert!((pose.position.x - 500.5).abs() < 0.001);
    assert!((pose.position.z - 500.0).abs() < 0.001);
}

#[test]
fn transform_compose_inverse_roundtrip() {
    let parent = Transform::new(Vec3::new(3.0, 1.0, -2.0), Quat::from_yaw(1.1));
    let child = Transform::new(Vec3::new(0.5, 0.2, -1.0), Quat::from_yaw(-0.4));
    let world = parent.compose(&child);
    let back = parent.to_local(world.position);
    assert!(back.distance(child.position) < 0.001);
    let identity = parent.compose(&parent.inverse());
    assert!(identity.position.length() < 0.001);
}
