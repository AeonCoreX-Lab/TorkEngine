//! Measured GI cost contract: robust summaries, sample floor,
//! calibration transfer, JSON interchange with the harness /
//! editor, measured budget selection, and the switcher's
//! measured-cost gates.

use tork_gpu::{
    estimate_gi_cost, select_gi_tier, select_gi_tier_measured, summarise_ms, GiCostError,
    GiCostProvenance, GiCostSource, GiDeviceCaps, GiMeasuredCostTable, GiMeasuredSample, GiMode,
    GiSceneSize, GiSwitcherConfig, GiTier, GiTierRequest, GiTierSwitcher, WorldGiPreference,
};

fn samples(mode: GiMode, base_ms: f32, count: u32) -> Vec<GiMeasuredSample> {
    (0..count)
        .map(|i| GiMeasuredSample {
            mode,
            // Deterministic small spread around the base.
            gpu_ms: base_ms * (1.0 + ((i % 5) as f32 - 2.0) * 0.02),
            cpu_ms: Some(0.05),
            frame: i as u64,
        })
        .collect()
}

fn capable() -> GiDeviceCaps {
    GiDeviceCaps {
        world_gi_supported: true,
        vram_mb: 8192,
        mobile: false,
    }
}

#[test]
fn summary_is_robust_and_rejects_bad_values() {
    let mut values: Vec<f32> = (1..=20).map(|v| v as f32).collect();
    values.push(f32::NAN);
    values.push(-3.0);
    values.push(f32::INFINITY);
    let summary = summarise_ms(GiMode::Ssgi, &values).expect("summary");
    assert_eq!(summary.samples, 20);
    assert_eq!(summary.rejected, 3);
    assert_eq!(summary.median_ms, 10.5);
    // Nearest-rank p95 of 1..=20 is the 19th value.
    assert_eq!(summary.p95_ms, 19.0);
    assert_eq!(summary.min_ms, 1.0);
    assert_eq!(summary.max_ms, 20.0);
    assert!(summarise_ms(GiMode::Ssgi, &[f32::NAN]).is_none());
    assert!(summarise_ms(GiMode::Ssgi, &[]).is_none());
}

#[test]
fn table_enforces_sample_floor_and_relative_baseline() {
    let scene = GiSceneSize::default();
    let mut stream = samples(GiMode::ScreenSpace, 0.4, 30);
    stream.extend(samples(GiMode::BrixelSsgi, 2.0, 30));
    stream.extend(samples(GiMode::Cascade, 1.0, 5)); // under floor
    let table = GiMeasuredCostTable::from_samples(
        GiCostProvenance::RealGpu,
        "Test GPU",
        scene,
        &stream,
        15,
        12,
    )
    .expect("table");
    assert_eq!(table.modes().len(), 2);
    assert_eq!(table.insufficient, vec![GiMode::Cascade]);
    assert_eq!(table.warmup_discarded, 12);
    let ultra = table.get(GiMode::BrixelSsgi).expect("ultra summary");
    let relative = ultra.relative_to_screen_space.expect("relative");
    assert!((relative - 5.0).abs() < 0.1, "relative={relative}");
    assert_eq!(ultra.cpu_median_ms, Some(0.05));

    // Nothing over the floor is an error, not an empty table.
    let err = GiMeasuredCostTable::from_samples(
        GiCostProvenance::LavapipeCi,
        "llvmpipe",
        scene,
        &samples(GiMode::Ssgi, 1.0, 3),
        15,
        0,
    );
    assert_eq!(err, Err(GiCostError::NoUsableModes));
    // Lavapipe numbers never calibrate a shipping budget.
    assert!(!GiCostProvenance::LavapipeCi.may_calibrate_budget());
    assert!(GiCostProvenance::RealGpu.may_calibrate_budget());
}

#[test]
fn calibrated_cost_transfers_device_factor_not_absolute_ms() {
    let measured_scene = GiSceneSize {
        width: 640,
        height: 360,
        allocated_bricks: 512,
        triangle_count: 2048,
    };
    // Device measures exactly 2x the planning estimate for SSGI.
    let estimate = estimate_gi_cost(GiMode::Ssgi, &measured_scene).est_ms;
    let stream = samples(GiMode::Ssgi, estimate * 2.0, 60);
    let table = GiMeasuredCostTable::from_samples(
        GiCostProvenance::RealGpu,
        "Test GPU",
        measured_scene,
        &stream,
        15,
        0,
    )
    .expect("table");

    let exact = table.calibrated_cost(GiMode::Ssgi, &measured_scene);
    assert_eq!(exact.source, GiCostSource::Measured);
    assert!((exact.ms - estimate * 2.0).abs() < 0.01);

    let bigger = GiSceneSize::default(); // 1920x1080
    let transferred = table.calibrated_cost(GiMode::Ssgi, &bigger);
    assert_eq!(transferred.source, GiCostSource::Calibrated);
    let expected = estimate_gi_cost(GiMode::Ssgi, &bigger).est_ms * 2.0;
    assert!(
        (transferred.ms - expected).abs() < 0.01,
        "ms={} expected={expected}",
        transferred.ms
    );
    assert!(transferred.confidence < exact.confidence);
    assert!(transferred.confidence > 0.5);

    // Unmeasured mode stays a labelled planning estimate.
    let unmeasured = table.calibrated_cost(GiMode::Cascade, &bigger);
    assert_eq!(unmeasured.source, GiCostSource::PlanningEstimate);
    assert_eq!(unmeasured.provenance, GiCostProvenance::PlanningEstimate);
    assert!(unmeasured.confidence <= 0.25);
}

#[test]
fn json_roundtrip_matches_harness_document() {
    let scene = GiSceneSize {
        width: 640,
        height: 360,
        allocated_bricks: 123,
        triangle_count: 456,
    };
    let mut stream = samples(GiMode::ScreenSpace, 0.5, 20);
    stream.extend(samples(GiMode::CascadeSsgi, 3.0, 20));
    let table = GiMeasuredCostTable::from_samples(
        GiCostProvenance::LavapipeCi,
        "llvmpipe (LLVM 18, 256 bits)",
        scene,
        &stream,
        15,
        18,
    )
    .expect("table");
    let json = table.to_json();
    let parsed = GiMeasuredCostTable::parse_json(&json).expect("parse");
    assert_eq!(parsed.provenance, GiCostProvenance::LavapipeCi);
    assert_eq!(parsed.adapter, "llvmpipe (LLVM 18, 256 bits)");
    assert_eq!(parsed.scene.width, 640);
    assert_eq!(parsed.scene.allocated_bricks, 123);
    assert_eq!(parsed.warmup_discarded, 18);
    assert_eq!(parsed.modes().len(), 2);
    let median = parsed.get(GiMode::CascadeSsgi).unwrap().median_ms;
    assert!((median - 3.0).abs() < 0.05);

    // The harness log line prefix is accepted verbatim.
    let line = format!("GI_COST_JSON {json}");
    assert!(GiMeasuredCostTable::parse_json(&line).is_ok());
    // Foreign / malformed documents are refused, not defaulted.
    assert_eq!(
        GiMeasuredCostTable::parse_json("{\"kind\":\"other\"}"),
        Err(GiCostError::NotGiCostDocument)
    );
    assert_eq!(
        GiMeasuredCostTable::parse_json(
            "{\"kind\":\"tork_gi_cost\",\"provenance\":\"magic\",\"width\":640,\"height\":360,\"modes\":{}}"
        ),
        Err(GiCostError::UnknownProvenance)
    );
}

#[test]
fn measured_selection_uses_measured_budget_not_estimate() {
    let scene = GiSceneSize::default();
    // Planning estimate says Ultra fits a 2 ms budget; the
    // device measures Ultra at 4 ms and High at 1 ms.
    let planning_ultra = estimate_gi_cost(GiMode::BrixelSsgi, &scene).est_ms;
    assert!(planning_ultra < 2.0, "planning ultra={planning_ultra}");
    let mut stream = samples(GiMode::BrixelSsgi, 4.0, 30);
    stream.extend(samples(GiMode::Brixel, 1.0, 30));
    stream.extend(samples(GiMode::Ssgi, 0.6, 30));
    stream.extend(samples(GiMode::ScreenSpace, 0.3, 30));
    let table = GiMeasuredCostTable::from_samples(
        GiCostProvenance::RealGpu,
        "Test GPU",
        scene,
        &stream,
        15,
        0,
    )
    .expect("table");
    let request = GiTierRequest {
        desired_tier: GiTier::Ultra,
        preference: WorldGiPreference::Brixel,
        budget_ms: Some(2.0),
        ..GiTierRequest::default()
    };
    // Estimate-only selection keeps Ultra (wrong on this device).
    let estimate_selection = select_gi_tier(&request, &capable(), &scene);
    assert_eq!(estimate_selection.mode, GiMode::BrixelSsgi);
    // Measured selection demotes to High and says why + source.
    let (selection, cost) = select_gi_tier_measured(&request, &capable(), &scene, &table);
    assert_eq!(selection.mode, GiMode::Brixel);
    assert_eq!(cost.source, GiCostSource::Measured);
    assert!((cost.ms - 1.0).abs() < 0.05);
    let line = selection
        .debug_snapshot(9, 0)
        .with_measured(cost.ms, cost.source.name())
        .to_debug_line();
    assert!(line.contains("measured_ms=1.0"), "{line}");
    assert!(line.contains("cost_source=measured"), "{line}");
    assert!(line.contains("downgrades=over_budget"), "{line}");
}

fn measured_switcher() -> GiTierSwitcher {
    GiTierSwitcher::new(
        GiMode::Brixel,
        WorldGiPreference::Brixel,
        GiSwitcherConfig {
            budget_ms: 16.0,
            demote_after_frames: 5,
            promote_after_frames: 10,
            promote_headroom: 0.7,
            min_dwell_frames: 0,
            gi_budget_ms: Some(2.0),
            min_tier: GiTier::Low,
            max_tier: GiTier::Ultra,
        },
    )
}

#[test]
fn switcher_demotes_on_gi_budget_even_when_frame_fits() {
    let mut sw = measured_switcher();
    // Frame fits (10 ms < 16 ms) but GI alone busts its budget.
    for _ in 0..4 {
        sw.observe_frame_measured(10.0, Some(3.0));
    }
    assert!(sw.poll_switch().is_none());
    sw.observe_frame_measured(10.0, Some(3.0));
    let event = sw.poll_switch().expect("GI-budget demotion");
    assert_eq!(event.from, GiMode::Brixel);
    assert_eq!(event.to, GiMode::Ssgi);
    assert_eq!(sw.last_gi_ms(), Some(3.0));
}

#[test]
fn switcher_promotion_gated_by_predicted_measured_cost() {
    let mut sw = measured_switcher();
    // Ultra predicted at 4 ms over a 2 ms GI budget: sustained
    // frame headroom must not promote into it.
    sw.set_predicted_cost(GiMode::BrixelSsgi, Some(4.0));
    sw.set_predicted_cost(GiMode::Brixel, Some(1.0));
    for _ in 0..30 {
        sw.observe_frame_measured(8.0, Some(1.0));
    }
    assert!(sw.poll_switch().is_none());
    assert_eq!(sw.current(), GiMode::Brixel);
    // Prediction improves (resolution drop / new table): the
    // headroom must be re-earned, then promotion lands.
    sw.set_predicted_cost(GiMode::BrixelSsgi, Some(1.5));
    for _ in 0..9 {
        sw.observe_frame_measured(8.0, Some(1.0));
    }
    assert!(sw.poll_switch().is_none());
    sw.observe_frame_measured(8.0, Some(1.0));
    let event = sw.poll_switch().expect("promotion after gate opens");
    assert_eq!(event.to, GiMode::BrixelSsgi);
}

#[test]
fn switcher_rejects_bad_gi_samples_and_applies_table() {
    let scene = GiSceneSize::default();
    let mut stream = samples(GiMode::Brixel, 1.0, 30);
    stream.extend(samples(GiMode::BrixelSsgi, 1.8, 30));
    let table = GiMeasuredCostTable::from_samples(
        GiCostProvenance::RealGpu,
        "Test GPU",
        scene,
        &stream,
        15,
        0,
    )
    .expect("table");
    let mut sw = measured_switcher();
    sw.apply_measured_table(&table, &scene);
    let predicted = sw.predicted_cost(GiMode::BrixelSsgi).expect("prediction");
    assert!((predicted - 1.8).abs() < 0.05);
    // Bad GI sample: counted, treated as missing (prediction
    // stands in), never as zero cost.
    sw.observe_frame_measured(8.0, Some(f32::NAN));
    assert_eq!(sw.rejected_samples(), 1);
    assert_eq!(sw.last_gi_ms(), None);
    // Invalid budget clears instead of gating on nonsense.
    sw.set_gi_budget_ms(Some(-1.0));
    assert_eq!(sw.gi_budget_ms(), None);
}
