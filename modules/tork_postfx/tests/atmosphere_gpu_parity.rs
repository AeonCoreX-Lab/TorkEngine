//! CPU <-> GPU LUT parity fixture: the texel values locked
//! here are asserted against shader readback in
//! `gpu/tork_gpu_selftest.gd` (lavapipe). Build parameters are
//! the parity contract in `atmosphere_gpu`: transmittance
//! 128x32/40 steps, multi-scatter 16x16, sky-view 96x48/32
//! steps, sun elevation 60 degrees azimuth 0, camera altitude
//! 0, Earth parameters, sun intensity 10.

use tork_postfx::atmosphere::*;
use tork_postfx::atmosphere_gpu::*;

fn fixture() -> (
    AtmosphereParams,
    TransmittanceLut,
    MultiScatterLut,
    SkyViewLut,
    [f32; 3],
) {
    let params = AtmosphereParams::default();
    let trans = TransmittanceLut::build(&params, 128, 32, TRANSMITTANCE_STEPS).unwrap();
    let ms = MultiScatterLut::build(&params, &trans, 16, 16).unwrap();
    let sun = sun_dir_from_elevation_azimuth(60f32.to_radians(), 0.0);
    let sky = SkyViewLut::build(&params, &trans, &ms, 96, 48, 0.0, sun, SKY_VIEW_STEPS).unwrap();
    (params, trans, ms, sky, sun)
}

fn assert_rgb(actual: [f32; 3], expected: [f32; 3], tol: f32, label: &str) {
    for ch in 0..3 {
        assert!(
            (actual[ch] - expected[ch]).abs() < tol,
            "{label} ch{ch}: {actual:?} vs {expected:?}"
        );
    }
}

#[test]
fn lavapipe_lut_fixture_values() {
    let (_params, trans, ms, sky, _sun) = fixture();
    let t = |x: usize, y: usize| trans.data[y * 128 + x];
    assert_rgb(
        t(127, 0),
        [0.9517961, 0.8875572, 0.801568],
        1e-6,
        "trans zenith",
    );
    assert_rgb(
        t(64, 0),
        [0.25999326, 0.045278605, 0.0013354972],
        1e-6,
        "trans horizon",
    );
    assert_rgb(t(0, 0), [0.0; 3], 1e-9, "trans below horizon");
    assert_rgb(
        t(64, 31),
        [0.99999756, 0.99999434, 0.9999861],
        1e-6,
        "trans top",
    );
    let m = |x: usize, y: usize| ms.data[y * 16 + x];
    assert_rgb(m(14, 0), [0.43619087, 0.4905972, 0.5930531], 1e-6, "ms day");
    assert_rgb(m(1, 0), [0.0; 3], 1e-9, "ms night");
    let s = |x: usize, y: usize| sky.data[y * 96 + x];
    assert_rgb(
        s(0, 47),
        [0.07878821, 0.1609063, 0.35576013],
        1e-6,
        "sky zenith",
    );
    assert_rgb(
        s(0, 24),
        [0.9040388, 1.07163, 1.1559962],
        1e-5,
        "sky horizon sun",
    );
    assert_rgb(
        s(48, 24),
        [0.8286592, 1.0205467, 1.1299889],
        1e-5,
        "sky horizon away",
    );
}

#[test]
fn lavapipe_apply_fixture_values() {
    let (params, trans, ms, sky, sun) = fixture();
    // 1x1 apply, forward = zenith, depth 0 (sky): sky-view
    // sample, no sun disc (sun is 30 degrees off zenith).
    assert_rgb(
        sky.sample([0.0, 1.0, 0.0]),
        [0.07878821, 0.1609063, 0.35576013],
        1e-6,
        "apply sky zenith",
    );
    // 1x1 apply, forward horizontal toward sun azimuth, depth
    // 10 km, scene grey 0.5: colour = scene * T + inscatter.
    let (inscatter, throughput) = aerial_perspective(
        &params,
        &trans,
        &ms,
        0.0,
        [0.0, 0.0, 1.0],
        sun,
        10.0,
        APPLY_STEPS,
    );
    assert_rgb(
        inscatter,
        [0.09504568, 0.17526516, 0.36009693],
        1e-6,
        "inscatter",
    );
    assert_rgb(
        throughput,
        [0.9027574, 0.8354078, 0.68715876],
        1e-6,
        "throughput",
    );
    let colour = [
        0.5 * throughput[0] + inscatter[0],
        0.5 * throughput[1] + inscatter[1],
        0.5 * throughput[2] + inscatter[2],
    ];
    assert_rgb(
        colour,
        [0.5464244, 0.59296906, 0.70367634],
        1e-6,
        "apply aerial",
    );
}

#[test]
fn texel_centre_mapping_roundtrips_through_sample() {
    let (params, trans, ms, _sky, _sun) = fixture();
    // Sampling exactly at a texel centre returns that texel.
    for (x, y) in [(0usize, 0usize), (64, 0), (127, 31), (30, 17)] {
        let mu = (x as f32 + 0.5) / 128.0 * 2.0 - 1.0;
        let alt = (y as f32 + 0.5) / 32.0 * params.atmosphere_height_km();
        assert_rgb(
            trans.sample(&params, alt, mu),
            trans.data[y * 128 + x],
            1e-7,
            "trans centre",
        );
    }
    for (x, y) in [(14usize, 0usize), (3, 9)] {
        let mu = (x as f32 + 0.5) / 16.0 * 2.0 - 1.0;
        let alt = (y as f32 + 0.5) / 16.0 * params.atmosphere_height_km();
        assert_rgb(
            ms.sample(&params, alt, mu),
            ms.data[y * 16 + x],
            1e-7,
            "ms centre",
        );
    }
    // Coordinate formula shared with the shader.
    let (u, v) = lut_sample_coords(128, 32, 0.5 / 32.0, 0.0078125);
    assert!((u - 64.0).abs() < 1e-6 && v.abs() < 1e-6, "coords {u} {v}");
}

#[test]
fn push_constant_packing_contract() {
    let mut push = AtmospherePush::lut(
        [128, 32],
        AtmosphereMode::Transmittance,
        0.0,
        [0.0, 0.86602545, 0.5],
    );
    push.mode = AtmosphereMode::MultiScatter;
    let bytes = push.pack();
    assert_eq!(bytes.len(), 96);
    let f = |i: usize| f32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
    assert_eq!([f(0), f(1), f(2), f(3)], [128.0, 32.0, 3.0, 0.0]);
    assert_eq!([f(4), f(5), f(6), f(7)], [0.0, 0.86602545, 0.5, 10.0]);
    assert_eq!(
        [f(8), f(9), f(10)],
        [0.0; 3],
        "legacy ms constant zeroed"
    );
    // Slot 11 carries the apply march steps (tier budget);
    // the parity default keeps fixture values unchanged.
    assert_eq!(f(11), APPLY_STEPS as f32);
    assert_eq!(push.dispatch_groups(), [16, 4]);
    assert_eq!(AtmosphereMode::Apply.as_f32(), 2.0);
    let (t, m, s) = lut_sizes(AtmosphereQuality::Budget);
    assert_eq!((t, m, s), ([128, 32], [16, 16], [96, 48]));
    let (t, m, s) = lut_sizes(AtmosphereQuality::Full);
    assert_eq!((t, m, s), ([256, 64], [32, 32], [200, 100]));
}
