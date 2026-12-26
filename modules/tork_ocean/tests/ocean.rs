use tork_ocean::Ocean;

#[test]
fn waves_are_real_bounded_and_move() {
    let ocean = Ocean::new(64, 100.0, 12.0, 42);
    let a = ocean.evaluate(0.0);
    let b = ocean.evaluate(1.5);
    assert_eq!(a.heights.len(), 64 * 64);
    assert!(a.heights.iter().all(|h| h.is_finite() && h.abs() < 10.0));
    // Surface actually changes over time.
    let moved: f32 = a.heights.iter().zip(&b.heights)
        .map(|(x, y)| (x - y).abs()).sum();
    assert!(moved > 1.0, "moved {moved}");
    // Mean height near zero.
    let mean: f32 = a.heights.iter().sum::<f32>() / a.heights.len() as f32;
    assert!(mean.abs() < 0.5, "mean {mean}");
    // Normals unit length, pointing up-ish.
    for n in &a.normals {
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        assert!((len - 1.0).abs() < 1e-4);
        assert!(n[1] > 0.0);
    }
}

#[test]
fn deterministic_per_seed_and_wind_matters() {
    let a = Ocean::new(32, 50.0, 8.0, 7).evaluate(0.5);
    let b = Ocean::new(32, 50.0, 8.0, 7).evaluate(0.5);
    assert_eq!(a.heights, b.heights);
    let calm = Ocean::new(32, 50.0, 2.0, 7).evaluate(0.5);
    let storm = Ocean::new(32, 50.0, 25.0, 7).evaluate(0.5);
    let amp = |v: &[f32]| v.iter().map(|h| h.abs()).fold(0.0f32, f32::max);
    assert!(amp(&storm.heights) > amp(&calm.heights));
}
