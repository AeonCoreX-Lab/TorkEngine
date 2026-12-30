use tork_scalability::exposure::*;
use tork_scalability::frame_budget::*;
use tork_scalability::light_cluster::*;
use tork_scalability::shadow_cascade::*;

#[test]
fn aces_rolls_off_highlights_instead_of_clipping() {
    assert_eq!(aces_filmic(0.0), 0.0);
    assert_eq!(aces_filmic(-1.0), 0.0);
    assert_eq!(aces_filmic(f32::NAN), 0.0);
    let mid = aces_filmic(0.18);
    assert!(mid > 0.05 && mid < 0.35, "mid grey {mid}");
    // Monotone, bounded, and bright values compress gradually:
    // doubling a bright input moves output far less than doubling
    // a dark input — the filmic shoulder.
    let (a, b, c) = (aces_filmic(1.0), aces_filmic(2.0), aces_filmic(8.0));
    assert!(a < b && b < c && c <= 1.0);
    assert!(c - b < b - a);
    let rgb = tonemap_rgb([4.0, 2.0, 1.0], 0.5);
    assert!(rgb[0] > rgb[1] && rgb[1] > rgb[2]);
    assert!((luminance([1.0, 1.0, 1.0]) - 1.0).abs() < 1e-6);
}

fn hist_of(lum: f32, n: usize) -> LuminanceHistogram {
    let mut h = LuminanceHistogram::new();
    for _ in 0..n {
        h.add(lum);
    }
    h
}

#[test]
fn histogram_percentiles_ignore_glare_outliers() {
    let mut h = hist_of(0.25, 990); // subject at EV -2
    for _ in 0..10 {
        h.add(256.0); // sun glints at EV +8
    }
    let metered = h.metered_ev(0.1, 0.9).unwrap();
    assert!((metered + 2.0).abs() < 0.4, "metered {metered}");
    assert!(h.percentile_ev(0.999).unwrap() > 4.0);
    assert!(LuminanceHistogram::new().percentile_ev(0.5).is_none());
    h.add(0.0);
    h.add(f32::NAN);
    assert_eq!(h.total(), 1000);
}

#[test]
fn auto_exposure_snaps_then_adapts_asymmetrically() {
    let mut ae = AutoExposure::new(ExposureConfig::default());
    // Dark scene (EV -2): exposure multiplier ~4x after snap.
    let m = ae.update(&hist_of(0.25, 100), 0.016);
    assert!(m > 3.0 && m < 5.5, "multiplier {m}");
    // Bright scene arrives: adaptation down is fast.
    let bright = hist_of(4.0, 100);
    for _ in 0..60 {
        ae.update(&bright, 1.0 / 60.0);
    }
    let ev_bright = ae.current_ev();
    assert!(ev_bright > 1.5, "ev {ev_bright}");
    // Back to dark for the same second: adaptation up is slower,
    // so EV has not fully returned.
    let dark = hist_of(0.25, 100);
    for _ in 0..60 {
        ae.update(&dark, 1.0 / 60.0);
    }
    assert!(ae.current_ev() > -1.0, "ev {}", ae.current_ev());
    // Clamps hold under extreme scenes.
    let mut ae2 = AutoExposure::new(ExposureConfig::default());
    ae2.update(&hist_of(1e6, 10), 0.016);
    assert!(ae2.current_ev() <= 4.0);
}

#[test]
fn cascade_splits_are_contiguous_and_near_weighted() {
    let cfg = CascadeConfig::default();
    let cascades = cascade_splits(&cfg);
    assert_eq!(cascades.len(), 4);
    assert!((cascades[0].near_m - cfg.near_m).abs() < 1e-6);
    assert!((cascades[3].far_m - cfg.far_m).abs() < 1e-6);
    for w in cascades.windows(2) {
        assert!((w[0].far_m - w[1].near_m).abs() < 1e-6);
        assert!(w[1].far_m > w[1].near_m);
    }
    // Near cascade covers far less range than the far cascade:
    // texels concentrate where the eye looks.
    let near_range = cascades[0].far_m - cascades[0].near_m;
    let far_range = cascades[3].far_m - cascades[3].near_m;
    assert!(near_range < far_range * 0.25);
    assert_eq!(cascade_for_depth(&cascades, 1.0), Some(0));
    assert_eq!(cascade_for_depth(&cascades, 1000.0), None);
    // Fade ramps only near a cascade's far edge, never on last.
    let c0 = cascades[0];
    assert_eq!(cascade_fade(&cascades, 0, c0.near_m, 0.1), 0.0);
    assert!(cascade_fade(&cascades, 0, c0.far_m, 0.1) > 0.99);
    assert_eq!(cascade_fade(&cascades, 3, cascades[3].far_m, 0.1), 0.0);
    // Degenerate config sanitises instead of panicking.
    let bad = CascadeConfig {
        near_m: -1.0,
        far_m: 0.0,
        count: 99,
        lambda: f32::NAN,
        resolution: 0,
        fade_fraction: 9.0,
    };
    assert_eq!(cascade_splits(&bad).len(), 4);
}

#[test]
fn texel_snapping_stabilises_and_bias_scales_with_slope() {
    // Ortho width 40 m at 2048 texels: texel = 0.01953125 m.
    let snapped = snap_to_texel_grid([1.0, -2.007], 40.0, 2048);
    let texel = 40.0 / 2048.0;
    assert!((snapped[0] / texel).fract().abs() < 1e-4);
    assert!((snapped[0] - 1.0).abs() <= texel);
    // Sub-texel camera moves do not move the snapped centre.
    let again = snap_to_texel_grid([1.0 + texel * 0.1, -2.007], 40.0, 2048);
    assert_eq!(snapped, again);
    // Grazing surfaces get more bias than head-on ones; bigger
    // texels (far cascades) get proportionally more.
    assert!(depth_bias(0.02, 0.1) > depth_bias(0.02, 0.95));
    assert!(depth_bias(0.2, 0.5) > depth_bias(0.02, 0.5) * 9.0);
    assert!(normal_offset_m(0.02, 0.0) > normal_offset_m(0.02, 1.0));
    assert_eq!(normal_offset_m(0.02, 1.0), 0.0);
}

#[test]
fn budget_shares_sum_to_one() {
    let sum: f32 = PassKind::ALL.iter().map(|p| p.budget_share()).sum();
    assert!((sum - 1.0).abs() < 1e-6, "sum {sum}");
}

#[test]
fn governor_targets_bottleneck_and_respects_thermals() {
    let frame = [
        PassTiming {
            pass: PassKind::Geometry,
            ms: 5.0,
        },
        PassTiming {
            pass: PassKind::Shadows,
            ms: 6.0,
        },
        PassTiming {
            pass: PassKind::GlobalIllumination,
            ms: 2.0,
        },
        PassTiming {
            pass: PassKind::PostProcess,
            ms: 1.5,
        },
    ];
    let v = evaluate(&frame, 1000.0 / 60.0, ThermalState::Nominal);
    assert!(!v.over_budget || v.total_ms > v.effective_budget_ms);
    // Same frame on a hot device: tighter budget, actions ordered
    // with shadow relief early (shadows are the bottleneck).
    let hot = evaluate(&frame, 1000.0 / 60.0, ThermalState::Hot);
    assert!(hot.effective_budget_ms < v.effective_budget_ms);
    assert!(hot.over_budget);
    assert_eq!(hot.bottleneck, Some(PassKind::Shadows));
    assert_eq!(hot.actions.first(), Some(&DegradeAction::ShadowDistance));
    // Critical always caps frame rate.
    let crit = evaluate(&frame, 1000.0 / 60.0, ThermalState::Critical);
    assert!(crit.actions.contains(&DegradeAction::FrameRateCap));
    // Comfortable frame: no actions.
    let easy = [PassTiming {
        pass: PassKind::Geometry,
        ms: 3.0,
    }];
    let ok = evaluate(&easy, 1000.0 / 60.0, ThermalState::Nominal);
    assert!(!ok.over_budget && ok.actions.is_empty());
}

#[test]
fn dynamic_resolution_steps_with_dead_band() {
    let mut dr = DynamicResolution::default();
    assert_eq!(dr.update(16.0, 16.67), None); // dead band
    assert_eq!(dr.update(20.0, 16.67), Some(0.95));
    assert!((dr.update(30.0, 16.67).unwrap() - 0.85).abs() < 1e-6); // severe: 2 steps
    for _ in 0..40 {
        dr.update(30.0, 16.67);
    }
    assert_eq!(dr.scale(), 0.5); // floor
    assert!((dr.update(8.0, 16.67).unwrap() - 0.55).abs() < 1e-6); // recovers slowly
    assert_eq!(dr.update(f32::NAN, 16.67), None);
}

#[test]
fn clustered_lights_cull_and_cap() {
    let grid = ClusterGrid::default();
    assert_eq!(grid.cluster_count(), 16 * 9 * 24);
    // Exponential slices: near slices are thinner than far ones.
    let (a0, b0) = grid.slice_depth_range(0);
    let (a1, b1) = grid.slice_depth_range(23);
    assert!(b0 - a0 < (b1 - a1) * 0.05);
    assert!(grid.slice_for_depth(1.0) < grid.slice_for_depth(50.0));

    let lights = [
        // In front of camera, centre.
        CullLight {
            position: [0.0, 0.0, -10.0],
            radius_m: 3.0,
            casts_shadow: true,
        },
        // Behind camera: culled.
        CullLight {
            position: [0.0, 0.0, 5.0],
            radius_m: 1.0,
            casts_shadow: false,
        },
        // Far beyond far plane: culled.
        CullLight {
            position: [0.0, 0.0, -500.0],
            radius_m: 2.0,
            casts_shadow: false,
        },
    ];
    let out = assign_lights(&grid, &lights, 8);
    assert_eq!(out.culled_lights, 2);
    let assigned: usize = out.clusters.iter().map(|c| c.len()).sum();
    assert!(assigned > 0);
    assert!(out.clusters.iter().all(|c| c.iter().all(|&i| i == 0)));

    // Cap enforcement with shadow preference: fill one area with
    // many lights, cap 2 — clusters never exceed the cap and
    // overflow is counted, not silent.
    let many: Vec<CullLight> = (0..40)
        .map(|i| CullLight {
            position: [0.0, 0.0, -10.0],
            radius_m: 3.0,
            casts_shadow: i % 5 == 0,
        })
        .collect();
    let capped = assign_lights(&grid, &many, 2);
    assert!(capped.clusters.iter().all(|c| c.len() <= 2));
    assert!(capped.overflow_dropped > 0);
    // Every non-empty cluster kept at least one shadow caster.
    for cell in capped.clusters.iter().filter(|c| !c.is_empty()) {
        assert!(cell.iter().any(|&i| many[i as usize].casts_shadow));
    }
}
