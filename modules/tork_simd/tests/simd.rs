use proptest::prelude::*;
use tork_simd::*;

fn sample(n: usize) -> Soa3 {
    Soa3::from_points(
        &(0..n)
            .map(|i| [i as f32 * 0.5, (i % 7) as f32 - 3.0, -(i as f32) * 0.25])
            .collect::<Vec<_>>(),
    )
}

#[test]
fn integrate_matches_scalar_including_tail() {
    for n in [0usize, 1, 7, 8, 9, 100, 1000] {
        let vel = sample(n);
        let mut a = sample(n);
        let mut b = sample(n);
        integrate(&mut a, &vel, 0.016);
        integrate_scalar(&mut b, &vel, 0.016);
        assert_eq!(a, b, "n={n}");
    }
}

#[test]
fn distance2_matches_scalar() {
    let pts = sample(333);
    let mut a = vec![0.0; 333];
    let mut b = vec![0.0; 333];
    distance2_batch(&pts, [1.0, 2.0, 3.0], &mut a);
    distance2_scalar(&pts, [1.0, 2.0, 3.0], &mut b);
    for (x, y) in a.iter().zip(&b) {
        assert!((x - y).abs() <= 1e-3 * y.abs().max(1.0));
    }
}

#[test]
fn glam_transform_identity_and_translate() {
    let pts = [glam::Vec3A::new(1.0, 2.0, 3.0)];
    let mut out = [glam::Vec3A::ZERO];
    transform_points(&pts, glam::Mat4::IDENTITY, &mut out);
    assert_eq!(out[0], pts[0]);
    transform_points(
        &pts,
        glam::Mat4::from_translation(glam::Vec3::new(10.0, 0.0, 0.0)),
        &mut out,
    );
    assert_eq!(out[0], glam::Vec3A::new(11.0, 2.0, 3.0));
}

proptest! {
    /// Invariant: SIMD kernels agree with the scalar reference for
    /// arbitrary finite inputs and lengths (tails included).
    #[test]
    fn prop_simd_equals_scalar(
        raw in prop::collection::vec(-100.0f32..100.0, 0..300),
        dt in -1.0f32..1.0,
    ) {
        let n = raw.len() / 3;
        let points: Vec<[f32; 3]> = raw.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
        let vel = Soa3::from_points(&points);
        let mut a = Soa3::from_points(&points);
        let mut b = a.clone();
        integrate(&mut a, &vel, dt);
        integrate_scalar(&mut b, &vel, dt);
        prop_assert_eq!(a.len(), n);
        for i in 0..n {
            for axis in 0..3 {
                let (x, y) = (a.get(i)[axis], b.get(i)[axis]);
                prop_assert!((x - y).abs() <= 1e-4 * y.abs().max(1.0), "{x} vs {y}");
            }
        }
        let mut da = vec![0.0; n];
        let mut db = vec![0.0; n];
        distance2_batch(&vel, [1.0, -2.0, 0.5], &mut da);
        distance2_scalar(&vel, [1.0, -2.0, 0.5], &mut db);
        for (x, y) in da.iter().zip(&db) {
            prop_assert!((x - y).abs() <= 1e-3 * y.abs().max(1.0));
        }
    }
}
