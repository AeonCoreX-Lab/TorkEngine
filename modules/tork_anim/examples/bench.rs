//! cargo run --release --example bench
use std::time::Instant;
use tork_anim::math::{Quat, Transform, Vec3};
use tork_anim::{sample_batch, AnimScratch, Clip, Instance, Keyframe, Skeleton, Track, TwoBoneIk};

fn main() {
    // 64-joint chain skeleton + bend clip.
    let joints = 64;
    let skel = Skeleton::new(
        (0..joints).map(|i| format!("j{i}")).collect(),
        (0..joints).map(|i| i as i32 - 1).collect(),
        (0..joints)
            .map(|i| {
                if i == 0 {
                    Transform::IDENTITY
                } else {
                    Transform::from_translation(Vec3::new(0.0, 0.1, 0.0))
                }
            })
            .collect(),
    )
    .unwrap();
    let tracks: Vec<Track> = (0..joints)
        .map(|i| Track {
            keys: (0..=4)
                .map(|k| Keyframe {
                    time: k as f32 * 0.25,
                    transform: Transform {
                        translation: if i == 0 { Vec3::ZERO } else { Vec3::new(0.0, 0.1, 0.0) },
                        rotation: Quat::axis_angle(Vec3::Z, (k as f32 - 2.0) * 0.05),
                        scale: Vec3::ONE,
                    },
                })
                .collect(),
        })
        .collect();
    let clips = vec![Clip::new("wave".into(), 1.0, tracks).unwrap()];

    for (label, with_ik) in [("sample+blend", false), ("sample+blend+ik", true)] {
        let instances: Vec<Instance> = (0..256)
            .map(|i| {
                let mut inst = Instance::single(0, i as f32 * 0.01);
                inst.clip_b = Some(0);
                inst.time_b = 1.0 - i as f32 * 0.01;
                inst.blend = 0.5;
                if with_ik {
                    inst.ik = Some(TwoBoneIk::new(
                        10,
                        11,
                        12,
                        Vec3::new(0.15, 1.1, 0.05),
                        Vec3::Z,
                    ));
                }
                inst
            })
            .collect();
        let mut scratch = AnimScratch::new(joints);
        let mut out = vec![[0.0f32; 16]; 256 * joints];
        sample_batch(&skel, &clips, &instances, &mut scratch, &mut out);
        let t = Instant::now();
        for _ in 0..500 {
            sample_batch(&skel, &clips, &instances, &mut scratch, &mut out);
        }
        let dt = t.elapsed();
        println!(
            "{label}: 256 instances x {joints} joints x500 in {:?} ({:.2} us/batch, end_y={:.3})",
            dt,
            dt.as_secs_f64() * 1e6 / 500.0,
            out[63][13]
        );
    }
}
