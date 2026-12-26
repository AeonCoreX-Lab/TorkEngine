//! End-to-end ozz smoke test (feature `ozz` only):
//!   TORK_OZZ_DIR=/path/to/ozz-install \
//!   cargo run --features ozz --example ozz_smoke -- \
//!     skeleton.ozz animation.ozz
//! Samples a batch of instances and solves a batch of IK chains
//! through the shim, asserting sane output. Without the feature
//! it prints how to enable it and exits successfully.

#[cfg(not(feature = "ozz"))]
fn main() {
    println!("ozz feature off: rebuild with --features ozz and TORK_OZZ_DIR set (see README)");
}

#[cfg(feature = "ozz")]
fn main() {
    use std::path::Path;
    use tork_anim::ffi::{ik_two_bone_batch, OzzAsset, OzzIkChain};
    use tork_anim::math::Vec3;

    let args: Vec<String> = std::env::args().collect();
    assert!(args.len() == 3, "usage: ozz_smoke <skeleton.ozz> <animation.ozz>");
    let mut asset = OzzAsset::load(Path::new(&args[1]), Some(Path::new(&args[2])))
        .expect("load ozz archives");
    println!(
        "loaded: {} joints, duration {:.2}s",
        asset.joint_count(),
        asset.duration()
    );
    assert!(asset.joint_count() > 0);

    // Batch-sample 8 instances across the clip.
    let ratios: Vec<f32> = (0..8).map(|i| i as f32 / 7.0).collect();
    let mut out = vec![[0.0f32; 16]; 8 * asset.joint_count()];
    let n = asset.sample_batch(&ratios, None, &mut out).expect("sample batch");
    assert_eq!(n, 8);
    let last = asset.joint_count() - 1;
    let end0 = [out[last][12], out[last][13], out[last][14]];
    let end1 = [
        out[7 * asset.joint_count() + last][12],
        out[7 * asset.joint_count() + last][13],
        out[7 * asset.joint_count() + last][14],
    ];
    println!("end joint t=0: {end0:?}  t=1: {end1:?}");
    assert!(out.iter().flatten().all(|v| v.is_finite()));

    // Batch IK: chain along +Y, target bent toward +X.
    let mat = |y: f32| {
        let mut m = [0.0f32; 16];
        m[0] = 1.0;
        m[5] = 1.0;
        m[10] = 1.0;
        m[13] = y;
        m[15] = 1.0;
        m
    };
    let chains: Vec<OzzIkChain> = (0..4)
        .map(|i| OzzIkChain {
            start: mat(0.0),
            mid: mat(1.0),
            end: mat(2.0),
            target: Vec3::new(1.0, 1.0 + i as f32 * 0.1, 0.0),
            pole: Vec3::new(0.0, 0.0, 1.0),
            weight: 1.0,
            soften: 1.0,
            twist: 0.0,
        })
        .collect();
    let corrections = ik_two_bone_batch(&chains).expect("ik batch");
    println!("ik corrections[0]: start={:?} mid={:?}", corrections[0].0, corrections[0].1);
    assert!(corrections[0].0.w.abs() < 0.999, "start correction should rotate");
    println!("ozz smoke OK");
}
