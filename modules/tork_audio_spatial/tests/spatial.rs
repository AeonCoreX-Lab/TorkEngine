use tork_audio_spatial::math::Vec3;
use tork_audio_spatial::{spatialize, spatialize_batch, Listener, Mixer, Source, SourceInput, SpatialGain};

fn at(x: f32, y: f32, z: f32) -> Source {
    Source { position: Vec3::new(x, y, z), ..Source::default() }
}

#[test]
fn ahead_is_centred_and_full_gain() {
    let g = spatialize(&at(0.0, 0.0, -1.0), &Listener::default());
    assert!((g.left - g.right).abs() < 1e-6, "{g:?}");
    assert!(g.azimuth.abs() < 1e-6);
    assert!(g.itd_seconds < 1e-6);
    // Equal-power centre: each ear ~0.707 of common gain.
    assert!((g.left - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.01, "{g:?}");
}

#[test]
fn right_source_pans_right_with_itd() {
    let g = spatialize(&at(2.0, 0.0, 0.0), &Listener::default());
    assert!(g.right > g.left * 3.0, "{g:?}");
    assert!(g.delay_left);
    assert!(g.itd_seconds > 0.0004 && g.itd_seconds <= 0.0007, "{g:?}");
    let gl = spatialize(&at(-2.0, 0.0, 0.0), &Listener::default());
    assert!(gl.left > gl.right * 3.0);
    assert!(!gl.delay_left);
    assert!((gl.left - g.right).abs() < 1e-6);
}

#[test]
fn distance_attenuation_inverse_and_cutoff() {
    let near = spatialize(&at(0.0, 0.0, -1.0), &Listener::default());
    let far = spatialize(&at(0.0, 0.0, -4.0), &Listener::default());
    assert!((far.distance_gain - 0.25).abs() < 1e-6);
    assert!(far.left < near.left);
    let mut s = at(0.0, 0.0, -20.0);
    s.max_distance = 10.0;
    assert_eq!(spatialize(&s, &Listener::default()).left, 0.0);
    // Inside min_distance: no boost above 1.
    let inside = spatialize(&at(0.0, 0.0, -0.2), &Listener::default());
    assert_eq!(inside.distance_gain, 1.0);
}

#[test]
fn occlusion_and_air_reduce_and_muffle() {
    let clear = spatialize(&at(0.0, 0.0, -5.0), &Listener::default());
    let mut s = at(0.0, 0.0, -5.0);
    s.occlusion = 1.0;
    let occ = spatialize(&s, &Listener::default());
    assert!(occ.left < clear.left * 0.2, "{occ:?} vs {clear:?}");
    assert!(occ.muffle < 0.2);
    // Air: high band absorbed more than low, all <= 1.
    assert!(clear.air_bands[2] < clear.air_bands[1]);
    assert!(clear.air_bands[1] < clear.air_bands[0]);
    assert!(clear.air_bands[0] <= 1.0);
}

#[test]
fn behind_is_quieter_and_not_hard_panned() {
    let front = spatialize(&at(0.0, 0.0, -2.0), &Listener::default());
    let back = spatialize(&at(0.0, 0.0, 2.0), &Listener::default());
    assert!(back.left < front.left);
    assert!((back.left - back.right).abs() < 1e-6);
    assert!(back.azimuth.abs() > 3.0);
}

#[test]
fn listener_orientation_rotates_field() {
    // Listener facing +X: a source at +X is now ahead/centred.
    let listener = Listener { forward: Vec3::X, ..Listener::default() };
    let g = spatialize(&at(2.0, 0.0, 0.0), &listener);
    assert!((g.left - g.right).abs() < 1e-6, "{g:?}");
    // Degenerate basis must not NaN.
    let bad = Listener { forward: Vec3::Y, up: Vec3::Y, ..Listener::default() };
    let g2 = spatialize(&at(1.0, 1.0, 1.0), &bad);
    assert!(g2.left.is_finite() && g2.right.is_finite());
}

#[test]
fn doppler_approaching_raises_pitch() {
    let mut s = at(0.0, 0.0, -10.0);
    s.velocity = Vec3::new(0.0, 0.0, 34.3); // toward listener, 0.1 c
    let g = spatialize(&s, &Listener::default());
    assert!((g.doppler - 1.1).abs() < 0.01, "{g:?}");
    s.velocity = Vec3::new(0.0, 0.0, -34.3);
    assert!(spatialize(&s, &Listener::default()).doppler < 0.95);
}

#[test]
fn batch_matches_single_and_bounds() {
    let sources = [at(1.0, 0.0, -1.0), at(-3.0, 1.0, 0.0), at(0.0, 0.0, 5.0)];
    let mut out = [SpatialGain::default(); 2];
    assert_eq!(spatialize_batch(&sources, &Listener::default(), &mut out), 2);
    assert_eq!(out[0], spatialize(&sources[0], &Listener::default()));
    assert_eq!(out[1], spatialize(&sources[1], &Listener::default()));
}

#[test]
fn mixer_renders_panned_stereo_and_ramps() {
    let mut mixer = Mixer::new(48_000.0);
    let mono = vec![0.5f32; 480];
    let inputs = [SourceInput { source: at(1.0, 0.0, 0.0), mono: &mono }];
    let mut out = vec![0.0f32; 960];
    mixer.mix(&inputs, &Listener::default(), &mut out);
    let energy = |ch: usize| out.iter().skip(ch).step_by(2).map(|v| v * v).sum::<f32>();
    assert!(energy(1) > energy(0) * 4.0, "right should dominate: {} vs {}", energy(0), energy(1));
    assert!(out.iter().all(|v| v.is_finite()));
    // Second block continues without a click-sized jump.
    let mut out2 = vec![0.0f32; 960];
    mixer.mix(&inputs, &Listener::default(), &mut out2);
    assert!((out2[1] - out[959]).abs() < 0.05);
}

#[test]
fn mixer_occlusion_muffles_high_frequency() {
    // Alternating signal = Nyquist-ish; occluded low-pass must
    // shrink it far more than the clear path.
    let mono: Vec<f32> = (0..480).map(|i| if i % 2 == 0 { 0.8 } else { -0.8 }).collect();
    let render = |occ: f32| {
        let mut mixer = Mixer::new(48_000.0);
        let mut s = at(0.0, 0.0, -1.0);
        s.occlusion = occ;
        let inputs = [SourceInput { source: s, mono: &mono }];
        let mut out = vec![0.0f32; 960];
        mixer.mix(&inputs, &Listener::default(), &mut out);
        out.iter().skip(480).map(|v| v.abs()).sum::<f32>()
    };
    assert!(render(1.0) < render(0.0) * 0.5);
}

#[test]
fn mixer_many_sources_finite_and_bounded() {
    let mut mixer = Mixer::new(48_000.0);
    let mono: Vec<f32> = (0..256).map(|i| (i as f32 * 0.1).sin() * 0.2).collect();
    let inputs: Vec<SourceInput> = (0..64)
        .map(|i| SourceInput {
            source: at((i % 8) as f32 - 4.0, 0.0, -((i / 8) as f32) - 1.0),
            mono: &mono,
        })
        .collect();
    let mut out = vec![0.0f32; 512];
    mixer.mix(&inputs, &Listener::default(), &mut out);
    assert!(out.iter().all(|v| v.is_finite()));
    assert_eq!(mixer.last_gains().len(), 64);
}
