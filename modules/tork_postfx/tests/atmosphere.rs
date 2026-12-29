use tork_postfx::atmosphere::*;

fn build_all(
    sun_elev_deg: f32,
) -> (
    AtmosphereParams,
    TransmittanceLut,
    MultiScatterLut,
    SkyViewLut,
) {
    let params = AtmosphereParams::default();
    let trans = TransmittanceLut::build(&params, 128, 32, 40).unwrap();
    let ms = MultiScatterLut::build(&params, &trans, 16, 16).unwrap();
    let sun = sun_dir_from_elevation_azimuth(sun_elev_deg.to_radians(), 0.0);
    let sky = SkyViewLut::build(&params, &trans, &ms, 96, 48, 0.0, sun, 32).unwrap();
    (params, trans, ms, sky)
}

#[test]
fn transmittance_zenith_beats_horizon_and_blue_is_absorbed_most() {
    let params = AtmosphereParams::default();
    let lut = TransmittanceLut::build(&params, 128, 32, 40).unwrap();
    let zenith = lut.sample(&params, 0.0, 1.0);
    let horizon = lut.sample(&params, 0.0, 0.0);
    for ch in 0..3 {
        assert!(
            zenith[ch] > horizon[ch],
            "ch{ch}: {zenith:?} vs {horizon:?}"
        );
        assert!((0.0..=1.0).contains(&zenith[ch]));
    }
    // Rayleigh: blue extinguished most along the long path.
    assert!(horizon[2] < horizon[0]);
    // Higher altitude => clearer.
    let high = lut.sample(&params, 50.0, 0.0);
    assert!(high[2] > horizon[2]);
    // Below-horizon ray hits ground: zero.
    assert!(lut.sample(&params, 0.0, -0.5).iter().all(|v| *v < 1e-20));
}

#[test]
fn noon_sky_is_blue_sunset_is_red_night_is_dark() {
    let (_p, _t, _m, noon) = build_all(60.0);
    let zenith = noon.sample([0.0, 1.0, 0.0]);
    assert!(
        zenith[2] > zenith[0],
        "noon zenith should be blue: {zenith:?}"
    );
    assert!(zenith[2] > 0.01);

    let (_p, _t, _m, sunset) = build_all(2.0);
    // Looking toward the sun near the horizon at sunset.
    let toward = sunset.sample(sun_dir_from_elevation_azimuth(0.03, 0.0));
    assert!(
        toward[0] > toward[2],
        "sunset horizon should be red-dominant: {toward:?}"
    );

    let (_p, _t, _m, night) = build_all(-25.0);
    let night_zenith = night.sample([0.0, 1.0, 0.0]);
    assert!(
        night_zenith[2] < zenith[2] * 0.02,
        "night should be near-dark: {night_zenith:?} vs noon {zenith:?}"
    );
}

#[test]
fn sky_view_uv_roundtrips() {
    for dir in [
        [0.0, 1.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.3, 0.2, -0.9],
        [-0.5, -0.4, 0.7],
    ] {
        let (u, v) = sky_view_uv(dir);
        let back = sky_view_dir(u, v);
        let l = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
        for ch in 0..3 {
            assert!((back[ch] - dir[ch] / l).abs() < 1e-4, "{dir:?} -> {back:?}");
        }
    }
}

#[test]
fn aerial_perspective_fades_with_distance() {
    let (params, trans, ms, _sky) = build_all(45.0);
    let sun = sun_dir_from_elevation_azimuth(45f32.to_radians(), 0.0);
    let (near_in, near_t) =
        aerial_perspective(&params, &trans, &ms, 0.0, [0.0, 0.05, 1.0], sun, 0.1, 16);
    let (far_in, far_t) =
        aerial_perspective(&params, &trans, &ms, 0.0, [0.0, 0.05, 1.0], sun, 80.0, 32);
    for ch in 0..3 {
        assert!(far_t[ch] < near_t[ch]);
        assert!(far_in[ch] > near_in[ch]);
        assert!((0.0..=1.0).contains(&far_t[ch]));
    }
}

#[test]
fn sun_disc_only_inside_angular_radius_and_reddened_at_sunset() {
    let params = AtmosphereParams::default();
    let trans = TransmittanceLut::build(&params, 128, 32, 40).unwrap();
    let sun_noon = sun_dir_from_elevation_azimuth(60f32.to_radians(), 0.0);
    let disc = sun_disc_radiance(&params, &trans, 0.0, sun_noon, sun_noon, 0.00465);
    assert!(disc[0] > 1.0);
    let off = sun_disc_radiance(&params, &trans, 0.0, [0.0, 1.0, 0.0], sun_noon, 0.00465);
    assert_eq!(off, [0.0; 3]);
    let sun_set = sun_dir_from_elevation_azimuth(1f32.to_radians(), 0.0);
    let disc_set = sun_disc_radiance(&params, &trans, 0.0, sun_set, sun_set, 0.00465);
    assert!(
        disc_set[0] > disc_set[2] * 2.0,
        "sunset disc reddened: {disc_set:?}"
    );
}

#[test]
fn multi_scatter_is_positive_by_day_zero_at_night_and_validation_holds() {
    let params = AtmosphereParams::default();
    let trans = TransmittanceLut::build(&params, 64, 16, 24).unwrap();
    let ms = MultiScatterLut::build(&params, &trans, 16, 16).unwrap();
    let day = ms.sample(&params, 0.0, 0.8);
    let night = ms.sample(&params, 0.0, -0.9);
    assert!(day[2] > 0.0, "day MS: {day:?}");
    assert!(night[2] < day[2] * 0.05, "night MS: {night:?} vs {day:?}");
    assert!(day.iter().all(|v| v.is_finite()));

    let mut bad = params;
    bad.mie_g = 1.5;
    assert_eq!(bad.validate(), Err(AtmosphereError::BadMieG));
    bad = params;
    bad.top_radius_km = bad.ground_radius_km;
    assert_eq!(bad.validate(), Err(AtmosphereError::BadRadii));
    assert!(TransmittanceLut::build(&params, 1, 32, 40).is_err());
}

#[test]
fn phase_functions_are_normalised_and_forward_scattering() {
    // Numerical integral of Rayleigh phase over the sphere ~ 1.
    let n = 2000;
    let mut sum = 0.0f32;
    for i in 0..n {
        let mu = -1.0 + 2.0 * (i as f32 + 0.5) / n as f32;
        sum += rayleigh_phase(mu) * 2.0 / n as f32;
    }
    sum *= 2.0 * std::f32::consts::PI;
    assert!((sum - 1.0).abs() < 0.01, "rayleigh integral {sum}");
    assert!(mie_phase(1.0, 0.8) > mie_phase(0.0, 0.8) * 5.0);
    assert!(mie_phase(0.0, 0.8) > mie_phase(-1.0, 0.8));
}
