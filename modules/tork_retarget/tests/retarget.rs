use tork_retarget::*;

fn approx(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() < eps
}

/// Simple humanoid-ish rig; `scale` multiplies every offset,
/// `prefix` renames bones the way another DCC tool might.
fn humanoid(scale: f32, names: [&str; 7]) -> Skeleton {
    let s = |v: Vec3| v * scale;
    Skeleton::new(vec![
        Bone::new(names[0], None, s(Vec3::new(0.0, 1.0, 0.0))), // hips
        Bone::new(names[1], Some(0), s(Vec3::new(0.0, 0.4, 0.0))), // spine
        Bone::new(names[2], Some(1), s(Vec3::new(0.0, 0.4, 0.0))), // head
        Bone::new(names[3], Some(0), s(Vec3::new(0.15, -0.05, 0.0))), // thigh
        Bone::new(names[4], Some(3), s(Vec3::new(0.0, -0.45, 0.0))), // shin
        Bone::new(names[5], Some(4), s(Vec3::new(0.0, -0.45, 0.0))), // foot
        Bone::new(names[6], Some(1), s(Vec3::new(0.3, 0.3, 0.0))), // arm
    ])
    .unwrap()
}

const SRC: [&str; 7] = ["Hips", "Spine", "Head", "LeftUpLeg", "LeftLeg", "LeftFoot", "LeftArm"];
const DST: [&str; 7] =
    ["pelvis", "spine", "head", "thigh_l", "shin_l", "foot_l", "arm_l"];

#[test]
fn auto_mapping_matches_synonyms_and_prefixes() {
    let source = humanoid(1.0, SRC);
    let target = humanoid(1.0, DST);
    let mapping = BoneMapping::auto(&source, &target);
    assert_eq!(mapping.pairs.len(), 7, "pairs: {:?}", mapping.pairs);
    assert_eq!(mapping.target_for_source(0), Some(0)); // Hips -> pelvis
    assert_eq!(mapping.target_for_source(3), Some(3)); // LeftUpLeg -> thigh_l
    assert_eq!(mapping.target_for_source(4), Some(4)); // LeftLeg -> shin_l

    // Mixamo-style prefixes normalise away.
    let mixamo = Skeleton::new(vec![
        Bone::new("mixamorig:Hips", None, Vec3::new(0.0, 1.0, 0.0)),
        Bone::new("mixamorig:LeftArm", Some(0), Vec3::new(0.3, 0.3, 0.0)),
    ])
    .unwrap();
    let plain = Skeleton::new(vec![
        Bone::new("Hips", None, Vec3::new(0.0, 1.0, 0.0)),
        Bone::new("LeftArm", Some(0), Vec3::new(0.3, 0.3, 0.0)),
    ])
    .unwrap();
    assert_eq!(BoneMapping::auto(&mixamo, &plain).pairs.len(), 2);
}

#[test]
fn explicit_mapping_rejects_unknown_names() {
    let source = humanoid(1.0, SRC);
    let target = humanoid(1.0, DST);
    assert!(BoneMapping::by_names(&source, &target, &[("Hips", "nope")]).is_err());
    assert!(BoneMapping::by_names(&source, &target, &[("Hips", "pelvis")]).is_ok());
}

#[test]
fn proportion_scaling_root_motion_by_leg_ratio() {
    // Target is exactly twice the source's proportions.
    let source = humanoid(1.0, SRC);
    let target = humanoid(2.0, DST);
    let mapping = BoneMapping::auto(&source, &target);
    let retargeter =
        Retargeter::with_leg_chain(source, target, mapping, ("Hips", "LeftFoot"), ("pelvis", "foot_l"));
    assert!(approx(retargeter.root_scale, 2.0, 1e-4), "scale {}", retargeter.root_scale);

    let mut pose = Pose::rest(&retargeter.source);
    pose.root_position = Vec3::new(1.0, 0.5, -2.0);
    let out = retargeter.retarget(&pose);
    assert!(approx(out.root_position.x, 2.0, 1e-4));
    assert!(approx(out.root_position.y, 1.0, 1e-4));
    assert!(approx(out.root_position.z, -4.0, 1e-4));
}

#[test]
fn retargeted_pose_matches_scaled_source_geometry() {
    let source = humanoid(1.0, SRC);
    let target = humanoid(2.0, DST);
    let mapping = BoneMapping::auto(&source, &target);
    let retargeter = Retargeter::new(source, target, mapping);

    // Bend the source spine 30° about X and raise the thigh 45°.
    let mut pose = Pose::rest(&retargeter.source);
    pose.local_rotations[1] = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), 0.52);
    pose.local_rotations[3] = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), -0.79);

    let out = retargeter.retarget(&pose);
    let src_pos = pose.world_positions(&retargeter.source);
    let dst_pos = out.world_positions(&retargeter.target);
    // Uniform 2x proportions: every joint lands at 2x the source joint.
    for (i, (s, d)) in src_pos.iter().zip(dst_pos.iter()).enumerate() {
        assert!(
            d.distance(*s * 2.0) < 1e-3,
            "bone {i}: source {s:?} target {d:?}"
        );
    }
}

#[test]
fn retarget_rest_pose_stays_rest_despite_different_rest_rotation() {
    // Target arm rests rotated 40° down (A-pose-ish) vs source T-pose.
    let source = humanoid(1.0, SRC);
    let mut target = humanoid(1.0, DST);
    target.bones[6].rest_rotation =
        Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), -0.7);
    let mapping = BoneMapping::auto(&source, &target);
    let retargeter = Retargeter::new(source, target, mapping);
    let out = retargeter.retarget(&Pose::rest(&retargeter.source));
    // A rest source pose must produce the target's own rest pose.
    let got = out.world_positions(&retargeter.target);
    let want = retargeter.target.rest_world_positions();
    for (g, w) in got.iter().zip(want.iter()) {
        assert!(g.distance(*w) < 1e-4, "got {g:?} want {w:?}");
    }
}

#[test]
fn fabrik_reaches_target_within_tolerance() {
    // 4-joint chain, unit segments, hanging down -Y.
    let mut chain = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(0.0, -1.0, 0.0),
        Vec3::new(0.0, -2.0, 0.0),
        Vec3::new(0.0, -3.0, 0.0),
    ];
    let target = Vec3::new(1.5, -1.5, 0.5);
    let result = solve_fabrik(&mut chain, target, 1e-4, 64);
    assert!(result.reached, "error {}", result.error);
    assert!(chain[3].distance(target) < 1e-3);
    assert_eq!(chain[0], Vec3::ZERO); // root pinned
    for i in 0..3 {
        assert!(approx(chain[i].distance(chain[i + 1]), 1.0, 1e-4), "segment {i} stretched");
    }
}

#[test]
fn fabrik_unreachable_stretches_toward_target() {
    let mut chain = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(0.0, -1.0, 0.0),
        Vec3::new(0.0, -2.0, 0.0),
    ];
    let target = Vec3::new(10.0, 0.0, 0.0);
    let result = solve_fabrik(&mut chain, target, 1e-4, 64);
    assert!(!result.reached);
    // Fully extended along +X: end at x=2, error 8.
    assert!(approx(chain[2].x, 2.0, 1e-4) && approx(chain[2].y, 0.0, 1e-4));
    assert!(approx(result.error, 8.0, 1e-4));
    assert!(approx(chain[0].distance(chain[1]), 1.0, 1e-4));
    assert!(approx(chain[1].distance(chain[2]), 1.0, 1e-4));
}

#[test]
fn two_bone_ik_reaches_and_bends_toward_pole() {
    let root = Vec3::new(0.0, 1.0, 0.0);
    let mid = Vec3::new(0.0, 0.55, 0.0);
    let end = Vec3::new(0.0, 0.1, 0.0);
    // Foot target raised and forward; knee pole in front (+Z).
    let target = Vec3::new(0.0, 0.4, 0.3);
    let pole = Vec3::new(0.0, 0.5, 2.0);
    let (solved_mid, solved_end) = solve_two_bone(root, mid, end, target, pole);
    assert!(solved_end.distance(target) < 1e-3, "end {solved_end:?}");
    assert!(approx(root.distance(solved_mid), 0.45, 1e-4));
    assert!(approx(solved_mid.distance(solved_end), 0.45, 1e-4));
    assert!(solved_mid.z > 0.05, "knee should bend toward pole, mid {solved_mid:?}");

    // Unreachable: end clamps to full extension toward target.
    let (m2, e2) = solve_two_bone(root, mid, end, Vec3::new(0.0, -5.0, 0.0), pole);
    assert!(approx(root.distance(e2), 0.9, 1e-3));
    assert!(approx(root.distance(m2), 0.45, 1e-4));
}

#[test]
fn skeleton_validation_and_chain_length() {
    let bad = Skeleton::new(vec![
        Bone::new("child", Some(1), Vec3::ZERO),
        Bone::new("parent", None, Vec3::ZERO),
    ]);
    assert!(bad.is_err());
    let skel = humanoid(1.0, SRC);
    // Hips -> LeftFoot: 0.05-ish hip offset + 0.45 + 0.45.
    let leg = skel.chain_length(0, 5).unwrap();
    assert!(approx(leg, (0.15f32.powi(2) + 0.05f32.powi(2)).sqrt() + 0.9, 1e-4));
    assert!(skel.chain_length(5, 0).is_none());
}
