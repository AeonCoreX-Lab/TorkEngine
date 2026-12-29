//! Far impostor / screen-error LOD contract tests.

use tork_crowdvat::far_impostor::{
    assign_far_budget, screen_error_px, select_far_lod, select_impostor_view, FarImpostorDesc,
    FarImpostorError, FarLodInput, FarLodSwitcher, FarLodThresholds, FarLodTier, FarObjectKind,
    ImpostorChannels, ViewProjection,
};
use tork_crowdvat::impostor::{grid_frame, octa_encode};

fn view() -> ViewProjection {
    ViewProjection::default() // 1080p, 60 degree fov
}

fn prop_input(distance_m: f32) -> FarLodInput {
    FarLodInput {
        radius_m: 2.0,
        distance_m,
        cluster_error_m: 0.05,
        impostor_error_m: 0.15,
        has_cluster_lod: true,
        has_impostor: true,
    }
}

#[test]
fn screen_error_formula_matches_projection() {
    let v = view();
    // focal = 1080 / (2 tan 30deg) = 935.3 px; 0.1 m at 100 m
    // projects to ~0.935 px.
    let px = screen_error_px(0.1, 100.0, &v);
    assert!((px - 0.935).abs() < 0.01, "px={px}");
    // Halving distance doubles error; zero error is zero.
    assert!((screen_error_px(0.1, 50.0, &v) - 2.0 * px).abs() < 1e-4);
    assert_eq!(screen_error_px(0.0, 10.0, &v), 0.0);
    // Camera inside object: finite, huge.
    assert!(screen_error_px(0.1, 0.0, &v).is_finite());
    assert!(screen_error_px(0.1, f32::NAN, &v).is_finite());
}

#[test]
fn selection_walks_full_cluster_impostor_culled() {
    let t = FarObjectKind::Prop.default_thresholds();
    let v = view();
    // Near: full mesh.
    assert_eq!(
        select_far_lod(&prop_input(5.0), &t, &v),
        FarLodTier::FullMesh
    );
    // Mid: cluster error fits (0.05m at 40m = 1.17px <= 1.5),
    // impostor gated by min distance 60.
    assert_eq!(
        select_far_lod(&prop_input(40.0), &t, &v),
        FarLodTier::ClusterLod
    );
    // Far: impostor error fits (0.15 at 120m = 1.17px).
    assert_eq!(
        select_far_lod(&prop_input(120.0), &t, &v),
        FarLodTier::Impostor
    );
    // Very far: projected diameter 4m at 5000m = 0.75px < 1.5 cull.
    assert_eq!(
        select_far_lod(&prop_input(5000.0), &t, &v),
        FarLodTier::Culled
    );
}

#[test]
fn selection_respects_available_representations() {
    let t = FarObjectKind::Prop.default_thresholds();
    let v = view();
    let mut input = prop_input(120.0);
    input.has_impostor = false;
    assert_eq!(select_far_lod(&input, &t, &v), FarLodTier::ClusterLod);
    input.has_cluster_lod = false;
    assert_eq!(select_far_lod(&input, &t, &v), FarLodTier::FullMesh);
    // Kind defaults: terrain stricter than vegetation.
    let terrain = FarObjectKind::Terrain.default_thresholds();
    let veg = FarObjectKind::Vegetation.default_thresholds();
    assert!(terrain.max_error_px < veg.max_error_px);
    assert!(terrain.min_impostor_distance_m > veg.min_impostor_distance_m);
}

#[test]
fn impostor_descriptor_contract_validation() {
    let desc = FarImpostorDesc {
        kind: FarObjectKind::Vegetation,
        cols: 8,
        rows: 8,
        tile_size: 128,
        channels: ImpostorChannels::default(),
        center: [0.0, 2.0, 0.0],
        radius_m: 3.0,
        geometric_error_m: 0.2,
        alpha_threshold: 0.5,
    };
    assert_eq!(desc.validate(8192), Ok(()));
    assert_eq!(desc.atlas_width(), 1024);
    // 1024x1024 texels * (4+4+2) bytes.
    assert_eq!(desc.atlas_bytes(), 1024 * 1024 * 10);
    let (min, max) = desc.tile_uv_rect(2, 3);
    assert_eq!(min, [0.25, 0.375]);
    assert_eq!(max, [0.375, 0.5]);

    let mut bad = desc;
    bad.cols = 0;
    assert_eq!(bad.validate(8192), Err(FarImpostorError::EmptyGrid));
    bad = desc;
    bad.tile_size = 4;
    assert_eq!(bad.validate(8192), Err(FarImpostorError::TileTooSmall));
    bad = desc;
    bad.cols = 128;
    assert!(matches!(
        bad.validate(8192),
        Err(FarImpostorError::AtlasTooLarge { .. })
    ));
    bad = desc;
    bad.channels.normal = false;
    assert_eq!(bad.validate(8192), Err(FarImpostorError::LitWithoutNormal));
    bad.channels.unlit = true;
    assert_eq!(bad.validate(8192), Ok(()), "unlit sprite needs no normal");
    bad = desc;
    bad.radius_m = -1.0;
    assert_eq!(bad.validate(8192), Err(FarImpostorError::BadBounds));
    bad = desc;
    bad.geometric_error_m = f32::NAN;
    assert_eq!(bad.validate(8192), Err(FarImpostorError::BadGeometricError));
    bad = desc;
    bad.alpha_threshold = 0.0;
    assert_eq!(bad.validate(8192), Err(FarImpostorError::BadAlphaThreshold));
}

#[test]
fn octahedral_view_selection_agrees_with_bake_mapping() {
    // For a spread of directions (poles, fold, diagonals), the
    // selected tile is exactly grid_frame(octa_encode(dir)) — the
    // bake/playback agreement contract — and angular error is
    // bounded by tile density.
    let dirs: [[f32; 3]; 8] = [
        [0.0, 1.0, 0.0],
        [0.0, -1.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 0.0, -1.0],
        [1.0, 1.0, 1.0],
        [-2.0, 0.5, 1.0],
        [0.3, -1.0, -0.7],
        [5.0, 0.1, -5.0],
    ];
    for dir in dirs {
        let sel = select_impostor_view(dir, 8, 8);
        assert_eq!((sel.col, sel.row), grid_frame(octa_encode(dir), 8, 8));
        assert!(
            sel.angular_error_rad < 0.45,
            "dir={dir:?} err={}",
            sel.angular_error_rad
        );
        // Denser atlas never has larger worst error for this dir
        // than a coarse one by much; exact tile centres are exact.
        let dense = select_impostor_view(sel.tile_direction, 8, 8);
        assert_eq!((dense.col, dense.row), (sel.col, sel.row));
        assert!(dense.angular_error_rad < 1e-5);
    }
    // Zero direction encodes as up, does not NaN.
    let sel = select_impostor_view([0.0, 0.0, 0.0], 8, 8);
    assert!(sel.angular_error_rad.is_finite());
}

#[test]
fn hysteresis_stops_boundary_flicker() {
    let t = FarLodThresholds {
        max_error_px: 1.5,
        cull_below_px: 0.5,
        min_impostor_distance_m: 10.0,
        hysteresis_ratio: 0.25,
    };
    let v = view();
    // Impostor error 0.15m: error_px = 140.3/distance.
    // Budget crossing at d=93.5m; dead band ratio 0.25 means
    // enter impostor beyond d=124.7, leave inside d=74.8.
    let mut sw = FarLodSwitcher::new(t, &prop_input(50.0), &v);
    assert_eq!(sw.current(), FarLodTier::ClusterLod);
    // Hover around the raw boundary: no switch.
    for d in [90.0, 97.0, 92.0, 96.0, 94.0] {
        assert_eq!(
            sw.update(&prop_input(d), &v),
            FarLodTier::ClusterLod,
            "d={d}"
        );
    }
    // Clearly beyond: switch to impostor.
    assert_eq!(sw.update(&prop_input(140.0), &v), FarLodTier::Impostor);
    // Hover back inside raw boundary but within band: sticks.
    for d in [90.0, 85.0, 95.0] {
        assert_eq!(sw.update(&prop_input(d), &v), FarLodTier::Impostor, "d={d}");
    }
    // Clearly inside: back to cluster.
    assert_eq!(sw.update(&prop_input(60.0), &v), FarLodTier::ClusterLod);
}

#[test]
fn crossfade_is_monotone_across_the_band() {
    let t = FarObjectKind::Prop.default_thresholds();
    let v = view();
    let mut sw = FarLodSwitcher::new(t, &prop_input(30.0), &v);
    let mut last = -1.0f32;
    for d in [40.0, 60.0, 80.0, 100.0, 130.0, 180.0, 260.0] {
        sw.update(&prop_input(d), &v);
        let f = sw.crossfade();
        assert!((0.0..=1.0).contains(&f));
        assert!(
            f >= last,
            "crossfade must not go backwards as distance grows"
        );
        last = f;
    }
    assert_eq!(last, 1.0, "far away: fully impostor blend");
}

#[test]
fn far_budget_prefers_big_on_screen() {
    let t = FarObjectKind::Prop.default_thresholds();
    let v = view();
    // Big cliff (radius 20) and small shrub (radius 0.5), both
    // near enough to want full mesh; budget fits one full + rest
    // downgraded. Big object must keep the richer tier.
    let big = FarLodInput {
        radius_m: 20.0,
        ..prop_input(30.0)
    };
    let small = FarLodInput {
        radius_m: 0.5,
        ..prop_input(30.0)
    };
    let items = vec![(1u32, small), (2u32, big)];
    let assigned = assign_far_budget(&items, &t, &v, 130);
    let total: u32 = assigned.iter().map(|(_, tier)| tier.cost()).sum();
    assert!(total <= 130);
    let by_id = |id: u32| assigned.iter().find(|(i, _)| *i == id).unwrap().1;
    assert_eq!(by_id(2), FarLodTier::FullMesh);
    assert!(by_id(1) > FarLodTier::FullMesh, "small downgrades first");
    // Input order preserved.
    assert_eq!(assigned[0].0, 1);
    assert_eq!(assigned[1].0, 2);
}
