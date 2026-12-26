use tork_anim::math::{Quat, Transform, Vec3};
use tork_anim::{
    apply_additive, blend_two, sample_batch, solve_two_bone, AnimScratch, Clip, Instance,
    Keyframe, LoopMode, Skeleton, Track, TwoBoneIk,
};

/// root -> upper -> lower -> end, bones along +Y, 1 m each.
fn arm() -> Skeleton {
    Skeleton::new(
        vec!["root".into(), "upper".into(), "lower".into(), "end".into()],
        vec![-1, 0, 1, 2],
        vec![
            Transform::IDENTITY,
            Transform::from_translation(Vec3::new(0.0, 1.0, 0.0)),
            Transform::from_translation(Vec3::new(0.0, 1.0, 0.0)),
            Transform::from_translation(Vec3::new(0.0, 1.0, 0.0)),
        ],
    )
    .unwrap()
}

fn bend_clip() -> Clip {
    // Upper joint rotates 0 -> 90° about Z over 1 s.
    let mut tracks = vec![Track::default(); 4];
    tracks[1] = Track {
        keys: vec![
            Keyframe { time: 0.0, transform: Transform::from_translation(Vec3::new(0.0, 1.0, 0.0)) },
            Keyframe {
                time: 1.0,
                transform: Transform {
                    translation: Vec3::new(0.0, 1.0, 0.0),
                    rotation: Quat::axis_angle(Vec3::Z, std::f32::consts::FRAC_PI_2),
                    scale: Vec3::ONE,
                },
            },
        ],
    };
    Clip::new("bend".into(), 1.0, tracks).unwrap()
}

#[test]
fn skeleton_validation() {
    assert!(Skeleton::new(vec!["a".into()], vec![0], vec![Transform::IDENTITY]).is_err());
    assert!(Skeleton::new(vec![], vec![], vec![]).is_err());
    assert_eq!(arm().joint_index("lower"), Some(2));
}

#[test]
fn rest_pose_local_to_model() {
    let skel = arm();
    let mut model = [Transform::IDENTITY; 4];
    skel.local_to_model(&skel.rest, &mut model);
    assert!((model[3].translation - Vec3::new(0.0, 3.0, 0.0)).length() < 1e-6);
    let m = model[3].to_matrix();
    assert_eq!([m[12], m[13], m[14]], [0.0, 3.0, 0.0]);
}

#[test]
fn clip_sampling_and_loop_modes() {
    let skel = arm();
    let clip = bend_clip();
    let mut pose = [Transform::IDENTITY; 4];
    clip.sample(&skel, 0.5, LoopMode::Once, &mut pose);
    // Half-way: upper rotated 45°, end joint swung toward -X... 
    // (rotation about +Z takes +Y toward -X? Rz(θ)·Y = (-sinθ, cosθ,0))
    let mut model = [Transform::IDENTITY; 4];
    skel.local_to_model(&pose, &mut model);
    assert!(model[3].translation.x < -0.5, "{:?}", model[3].translation);
    assert!(model[3].translation.y > 1.5 && model[3].translation.y < 3.0);
    // Loop wraps, ping-pong reflects, once clamps.
    assert!((clip.wrap_time(1.25, LoopMode::Loop) - 0.25).abs() < 1e-6);
    assert!((clip.wrap_time(1.25, LoopMode::PingPong) - 0.75).abs() < 1e-6);
    assert_eq!(clip.wrap_time(5.0, LoopMode::Once), 1.0);
    assert!((clip.wrap_time(-0.25, LoopMode::Loop) - 0.75).abs() < 1e-6);
    // Missing tracks keep rest pose.
    clip.sample(&skel, 0.0, LoopMode::Once, &mut pose);
    assert_eq!(pose[2].translation, Vec3::new(0.0, 1.0, 0.0));
}

#[test]
fn blend_endpoints_and_midpoint() {
    let skel = arm();
    let clip = bend_clip();
    let (mut a, mut b, mut out) = ([Transform::IDENTITY; 4], [Transform::IDENTITY; 4], [Transform::IDENTITY; 4]);
    clip.sample(&skel, 0.0, LoopMode::Once, &mut a);
    clip.sample(&skel, 1.0, LoopMode::Once, &mut b);
    blend_two(&skel, &a, &b, 0.0, &mut out);
    assert!((out[1].rotation.dot(a[1].rotation).abs() - 1.0).abs() < 1e-5);
    blend_two(&skel, &a, &b, 1.0, &mut out);
    assert!((out[1].rotation.dot(b[1].rotation).abs() - 1.0).abs() < 1e-5);
    blend_two(&skel, &a, &b, 0.5, &mut out);
    let swung = out[1].rotation.rotate(Vec3::Y);
    assert!((swung.x + std::f32::consts::FRAC_1_SQRT_2).abs() < 0.01, "{swung:?}");
}

#[test]
fn additive_layer_applies_delta() {
    let skel = arm();
    let mut base = skel.rest.clone();
    let mut additive = skel.rest.clone();
    additive[1].translation.x += 0.4;
    apply_additive(&mut base, &additive, &skel.rest, 0.5);
    assert!((base[1].translation.x - 0.2).abs() < 1e-6);
    apply_additive(&mut base, &additive, &skel.rest, 0.0);
    assert!((base[1].translation.x - 0.2).abs() < 1e-6);
}

#[test]
fn two_bone_ik_reaches_target() {
    let skel = arm();
    let mut local = skel.rest.clone();
    let mut model = vec![Transform::IDENTITY; 4];
    // Chain upper(1)->lower(2)->end(3), each bone 1 m, root at y=1.
    // Target within reach (dist from upper ~1.41 < 2).
    let ik = TwoBoneIk::new(1, 2, 3, Vec3::new(1.0, 2.0, 0.0), Vec3::new(1.0, 0.0, 1.0));
    let end = solve_two_bone(&skel, &mut local, &mut model, &ik).unwrap();
    assert!((end - Vec3::new(1.0, 2.0, 0.0)).length() < 0.01, "end={end:?}");
    // Bone lengths preserved.
    skel.local_to_model(&local, &mut model);
    let upper_len = (model[2].translation - model[1].translation).length();
    let lower_len = (model[3].translation - model[2].translation).length();
    assert!((upper_len - 1.0).abs() < 1e-4 && (lower_len - 1.0).abs() < 1e-4);
    // Mid joint bends toward pole (+Z side).
    assert!(model[2].translation.z > 0.1, "mid={:?}", model[2].translation);
}

#[test]
fn two_bone_ik_unreachable_stretches_and_weight_zero_noop() {
    let skel = arm();
    let mut local = skel.rest.clone();
    let mut model = vec![Transform::IDENTITY; 4];
    let mut ik = TwoBoneIk::new(1, 2, 3, Vec3::new(0.0, 10.0, 0.0), Vec3::Z);
    let end = solve_two_bone(&skel, &mut local, &mut model, &ik).unwrap();
    // Fully stretched toward target: end near y = 1 + 2 = 3.
    assert!(end.y > 2.9 && end.y <= 3.01, "end={end:?}");
    // Weight 0 leaves pose alone.
    let mut local2 = skel.rest.clone();
    ik.weight = 0.0;
    ik.target = Vec3::new(1.0, 1.0, 0.0);
    let end2 = solve_two_bone(&skel, &mut local2, &mut model, &ik).unwrap();
    assert!((end2 - Vec3::new(0.0, 3.0, 0.0)).length() < 1e-6);
    assert_eq!(local2, skel.rest);
    // Invalid indices.
    let bad = TwoBoneIk::new(1, 2, 99, Vec3::ZERO, Vec3::Z);
    assert!(solve_two_bone(&skel, &mut local2, &mut model, &bad).is_none());
}

#[test]
fn batch_sample_blend_ik_matrices() {
    let skel = arm();
    let clips = vec![bend_clip()];
    let mut scratch = AnimScratch::new(4);
    let mut inst = Instance::single(0, 0.0);
    inst.clip_b = Some(0);
    inst.time_b = 1.0;
    inst.blend = 0.5;
    inst.loop_mode = LoopMode::Once; // Loop would wrap t=1.0 to 0
    let instances = [inst, Instance::single(0, 0.0), Instance::single(99, 0.0)];
    let mut out = vec![[0.0f32; 16]; 12];
    assert_eq!(sample_batch(&skel, &clips, &instances, &mut scratch, &mut out), 3);
    // Instance 1 at t=0: end at (0,3,0).
    assert_eq!([out[4 + 3][12], out[4 + 3][13]], [0.0, 3.0]);
    // Instance 0 blended half-way: end swung -X.
    assert!(out[3][12] < -0.5, "x={}", out[3][12]);
    // Missing clip -> rest pose.
    assert_eq!([out[8 + 3][12], out[8 + 3][13]], [0.0, 3.0]);
    // Output bound respected.
    let mut small = vec![[0.0f32; 16]; 5];
    assert_eq!(sample_batch(&skel, &clips, &instances, &mut scratch, &mut small), 1);
}

#[test]
fn quat_math_sanity() {
    let q = Quat::axis_angle(Vec3::Z, std::f32::consts::FRAC_PI_2);
    let v = q.rotate(Vec3::X);
    assert!((v - Vec3::Y).length() < 1e-6, "{v:?}");
    let inv = q.inverse().rotate(v);
    assert!((inv - Vec3::X).length() < 1e-6);
    // Opposite-vector from_to.
    let flip = Quat::from_to(Vec3::Y, Vec3::new(0.0, -1.0, 0.0));
    assert!((flip.rotate(Vec3::Y) - Vec3::new(0.0, -1.0, 0.0)).length() < 1e-5);
}
