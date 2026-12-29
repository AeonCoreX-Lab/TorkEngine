//! GI tier runtime-choice contract tests: selection caps, cost
//! model shape, switch hysteresis, debug line stability, and
//! agreement with the frame-graph preset.

use tork_gpu::{
    estimate_gi_cost, select_gi_tier, standard_frame, CompileOptions, FrameConfig, GiDeviceCaps,
    GiDowngradeReason, GiMode, GiSceneSize, GiSwitchReason, GiSwitcherConfig, GiTier,
    GiTierRequest, GiTierSwitcher, WorldGiPreference,
};

fn capable() -> GiDeviceCaps {
    GiDeviceCaps {
        world_gi_supported: true,
        vram_mb: 8192,
        mobile: false,
    }
}

fn request(tier: GiTier) -> GiTierRequest {
    GiTierRequest {
        desired_tier: tier,
        ..GiTierRequest::default()
    }
}

#[test]
fn ladder_maps_tiers_to_modes_for_both_preferences() {
    assert_eq!(
        GiTier::Low.mode(WorldGiPreference::Brixel),
        GiMode::ScreenSpace
    );
    assert_eq!(
        GiTier::Medium.mode(WorldGiPreference::Cascade),
        GiMode::Ssgi
    );
    assert_eq!(GiTier::High.mode(WorldGiPreference::Brixel), GiMode::Brixel);
    assert_eq!(
        GiTier::High.mode(WorldGiPreference::Cascade),
        GiMode::Cascade
    );
    assert_eq!(
        GiTier::Ultra.mode(WorldGiPreference::Brixel),
        GiMode::BrixelSsgi
    );
    assert_eq!(
        GiTier::Ultra.mode(WorldGiPreference::Cascade),
        GiMode::CascadeSsgi
    );
    // Round trip: every mode reports its rung, and preference
    // switching stays on the rung.
    for mode in [
        GiMode::ScreenSpace,
        GiMode::Ssgi,
        GiMode::Cascade,
        GiMode::Brixel,
        GiMode::CascadeSsgi,
        GiMode::BrixelSsgi,
    ] {
        assert_eq!(
            mode.with_preference(WorldGiPreference::Cascade).tier(),
            mode.tier()
        );
        assert_eq!(GiMode::from_name(mode.name()), Some(mode));
    }
    assert_eq!(GiMode::from_name("ddgi"), None);
}

#[test]
fn selection_honours_desired_tier_on_capable_device() {
    let sel = select_gi_tier(&request(GiTier::Ultra), &capable(), &GiSceneSize::default());
    assert_eq!(sel.mode, GiMode::BrixelSsgi);
    assert_eq!(sel.tier, GiTier::Ultra);
    assert!(sel.downgrades.is_empty());
    assert!(!sel.over_budget && !sel.from_override);
}

#[test]
fn hard_caps_beat_tier_and_override() {
    // No world-GI support: Ultra request lands on SSGI.
    let caps = GiDeviceCaps {
        world_gi_supported: false,
        ..capable()
    };
    let sel = select_gi_tier(&request(GiTier::Ultra), &caps, &GiSceneSize::default());
    assert_eq!(sel.mode, GiMode::Ssgi);
    assert_eq!(sel.downgrades, vec![GiDowngradeReason::WorldGiUnsupported]);

    // Even a user override cannot exceed hard caps.
    let req = GiTierRequest {
        user_override: Some(GiMode::CascadeSsgi),
        ..request(GiTier::Low)
    };
    let sel = select_gi_tier(&req, &caps, &GiSceneSize::default());
    assert_eq!(sel.mode, GiMode::Ssgi);
    assert!(sel.from_override);

    // Project switches: no world GI, no SSGI -> screen-space.
    let req = GiTierRequest {
        allow_world_gi: false,
        allow_ssgi: false,
        ..request(GiTier::Ultra)
    };
    let sel = select_gi_tier(&req, &capable(), &GiSceneSize::default());
    assert_eq!(sel.mode, GiMode::ScreenSpace);
    assert!(sel.downgrades.contains(&GiDowngradeReason::WorldGiDisabled));

    // SSGI disabled alone: combined mode drops to its world tier.
    let req = GiTierRequest {
        allow_ssgi: false,
        ..request(GiTier::Ultra)
    };
    let sel = select_gi_tier(&req, &capable(), &GiSceneSize::default());
    assert_eq!(sel.mode, GiMode::Brixel);
    assert_eq!(sel.downgrades, vec![GiDowngradeReason::SsgiDisabled]);
}

#[test]
fn vram_gate_walks_the_ladder_down() {
    // 2 GiB fits High exactly, not Ultra.
    let caps = GiDeviceCaps {
        vram_mb: 2048,
        ..capable()
    };
    let sel = select_gi_tier(&request(GiTier::Ultra), &caps, &GiSceneSize::default());
    assert_eq!(sel.tier, GiTier::High);
    assert_eq!(sel.downgrades, vec![GiDowngradeReason::VramGate]);

    // Unknown VRAM (0) fits only Low, whatever was asked.
    let caps = GiDeviceCaps {
        vram_mb: 0,
        ..capable()
    };
    let sel = select_gi_tier(&request(GiTier::Medium), &caps, &GiSceneSize::default());
    assert_eq!(sel.mode, GiMode::ScreenSpace);
}

#[test]
fn budget_caps_tier_but_not_user_override() {
    let scene = GiSceneSize::default();
    let ultra_ms = estimate_gi_cost(GiMode::BrixelSsgi, &scene).est_ms;
    let low_ms = estimate_gi_cost(GiMode::ScreenSpace, &scene).est_ms;
    let budget = (ultra_ms + low_ms) / 2.0;

    let req = GiTierRequest {
        budget_ms: Some(budget),
        ..request(GiTier::Ultra)
    };
    let sel = select_gi_tier(&req, &capable(), &scene);
    assert!(sel.cost.est_ms <= budget || sel.tier == GiTier::Low);
    assert!(sel.downgrades.contains(&GiDowngradeReason::OverBudget));

    // Override over budget: honoured, flagged, not downgraded.
    let req = GiTierRequest {
        budget_ms: Some(budget),
        user_override: Some(GiMode::BrixelSsgi),
        ..request(GiTier::Low)
    };
    let sel = select_gi_tier(&req, &capable(), &scene);
    assert_eq!(sel.mode, GiMode::BrixelSsgi);
    assert!(sel.over_budget);
    assert!(!sel.downgrades.contains(&GiDowngradeReason::OverBudget));

    // Invalid budget is ignored and flagged, never forces Low.
    let req = GiTierRequest {
        budget_ms: Some(f32::NAN),
        ..request(GiTier::High)
    };
    let sel = select_gi_tier(&req, &capable(), &scene);
    assert_eq!(sel.mode, GiMode::Brixel);
    assert_eq!(
        sel.downgrades,
        vec![GiDowngradeReason::InvalidBudgetIgnored]
    );
}

#[test]
fn cost_model_is_monotone_and_additive() {
    let scene = GiSceneSize::default();
    for pref in [WorldGiPreference::Brixel, WorldGiPreference::Cascade] {
        let costs: Vec<f32> = GiTier::ALL
            .iter()
            .map(|t| estimate_gi_cost(t.mode(pref), &scene).relative_units)
            .collect();
        assert!(
            costs.windows(2).all(|w| w[1] > w[0]),
            "ladder must cost strictly more per rung ({pref:?}): {costs:?}"
        );
    }
    // Combined modes cost more than either part.
    let ssgi = estimate_gi_cost(GiMode::Ssgi, &scene).relative_units;
    for (world, combined) in [
        (GiMode::Cascade, GiMode::CascadeSsgi),
        (GiMode::Brixel, GiMode::BrixelSsgi),
    ] {
        let w = estimate_gi_cost(world, &scene).relative_units;
        let c = estimate_gi_cost(combined, &scene).relative_units;
        assert!(c > w && c > ssgi);
    }
    // Monotone in resolution, bricks, triangles.
    let base = estimate_gi_cost(GiMode::Brixel, &scene);
    let bigger = GiSceneSize {
        width: 3840,
        height: 2160,
        ..scene
    };
    assert!(estimate_gi_cost(GiMode::Brixel, &bigger).relative_units > base.relative_units);
    let more_bricks = GiSceneSize {
        allocated_bricks: 8192,
        ..scene
    };
    assert!(estimate_gi_cost(GiMode::Brixel, &more_bricks).memory_mb > base.memory_mb);
    // Screen-space reference anchor: 1.0 unit at 1080p.
    let gather = estimate_gi_cost(GiMode::ScreenSpace, &scene);
    assert!((gather.relative_units - 1.0).abs() < 1e-6);
}

#[test]
fn pass_count_matches_frame_graph_preset() {
    // The cost model's pass counts must agree with what
    // standard_frame actually wires for each mode (default
    // sizing: 4 cascade levels).
    for mode in [
        GiMode::ScreenSpace,
        GiMode::Ssgi,
        GiMode::Cascade,
        GiMode::Brixel,
        GiMode::CascadeSsgi,
        GiMode::BrixelSsgi,
    ] {
        let config = FrameConfig {
            gi_mode: mode,
            ..FrameConfig::default()
        };
        let compiled = standard_frame(&config)
            .unwrap()
            .compile(CompileOptions::default())
            .unwrap();
        let gi_passes = compiled
            .pass_names()
            .iter()
            .filter(|n| n.starts_with("gi_") || n.starts_with("ssgi_"))
            .count() as u32;
        assert_eq!(
            estimate_gi_cost(mode, &GiSceneSize::default()).pass_count,
            gi_passes,
            "pass count drift for {}",
            mode.name()
        );
    }
}

#[test]
fn selection_applies_to_frame_config_and_mobile_shrinks_sizing() {
    let mobile = GiDeviceCaps {
        mobile: true,
        ..capable()
    };
    let sel = select_gi_tier(&request(GiTier::High), &mobile, &GiSceneSize::default());
    let desktop = select_gi_tier(&request(GiTier::High), &capable(), &GiSceneSize::default());
    assert!(sel.sizing.brixel_probe_tile > desktop.sizing.brixel_probe_tile);
    assert!(sel.sizing.brixel_octa_res < desktop.sizing.brixel_octa_res);

    let mut config = FrameConfig::default();
    sel.apply_to(&mut config);
    assert!(config.gi);
    assert_eq!(config.gi_mode, GiMode::Brixel);
    assert_eq!(config.gi_brixel_probe_tile, sel.sizing.brixel_probe_tile);
    // And the graph builds from the applied config.
    assert!(standard_frame(&config).is_ok());
}

fn switcher(initial: GiMode) -> GiTierSwitcher {
    GiTierSwitcher::new(
        initial,
        WorldGiPreference::Brixel,
        GiSwitcherConfig {
            budget_ms: 16.0,
            demote_after_frames: 5,
            promote_after_frames: 20,
            promote_headroom: 0.7,
            min_dwell_frames: 10,
            gi_budget_ms: None,
            min_tier: GiTier::Low,
            max_tier: GiTier::Ultra,
        },
    )
}

#[test]
fn switcher_demotes_fast_promotes_slow_and_dwells() {
    let mut sw = switcher(GiMode::Brixel);
    // 4 over-budget frames: not yet.
    for _ in 0..4 {
        sw.observe_frame(20.0);
    }
    assert!(sw.poll_switch().is_none());
    // 5th: demotion pending, applies only at poll.
    sw.observe_frame(20.0);
    assert_eq!(sw.current(), GiMode::Brixel);
    let ev = sw.poll_switch().expect("demotion");
    assert_eq!(ev.from, GiMode::Brixel);
    assert_eq!(ev.to, GiMode::Ssgi);
    assert_eq!(ev.reason, GiSwitchReason::DemotedOverBudget);
    assert_eq!(sw.current(), GiMode::Ssgi);

    // Dwell: immediate over-budget streak cannot demote again
    // until min_dwell frames pass.
    for _ in 0..9 {
        sw.observe_frame(20.0);
    }
    assert!(sw.poll_switch().is_none(), "dwell must block re-switch");
    for _ in 0..5 {
        sw.observe_frame(20.0);
    }
    assert!(sw.poll_switch().is_some(), "after dwell, demotion proceeds");

    // Promotion needs the long headroom streak (20), not 5.
    let mut sw = switcher(GiMode::ScreenSpace);
    for _ in 0..19 {
        sw.observe_frame(8.0); // < 16*0.7
    }
    assert!(sw.poll_switch().is_none());
    sw.observe_frame(8.0);
    let ev = sw.poll_switch().expect("promotion");
    assert_eq!(ev.to, GiMode::Ssgi);
    assert_eq!(ev.reason, GiSwitchReason::PromotedHeadroom);
}

#[test]
fn switcher_respects_bounds_forced_switch_and_bad_samples() {
    // Pinned at Low: headroom never promotes.
    let mut sw = GiTierSwitcher::new(
        GiMode::ScreenSpace,
        WorldGiPreference::Brixel,
        GiSwitcherConfig {
            max_tier: GiTier::Low,
            promote_after_frames: 2,
            ..Default::default()
        },
    );
    for _ in 0..50 {
        sw.observe_frame(1.0);
    }
    assert!(sw.poll_switch().is_none());
    assert_eq!(sw.current(), GiMode::ScreenSpace);

    // Forced switch is bounded by max tier: clamping to Low
    // lands on the current mode, so it is a no-op.
    sw.force(GiMode::BrixelSsgi);
    assert!(sw.poll_switch().is_none());
    assert_eq!(sw.current(), GiMode::ScreenSpace);
}

#[test]
fn forced_switch_and_rejected_samples() {
    let mut sw = switcher(GiMode::ScreenSpace);
    sw.force(GiMode::Brixel);
    assert_eq!(sw.current(), GiMode::ScreenSpace, "not before poll");
    let ev = sw.poll_switch().expect("forced switch");
    assert_eq!(ev.reason, GiSwitchReason::Forced);
    assert_eq!(sw.current(), GiMode::Brixel);
    assert_eq!(sw.switches_total(), 1);

    // Forcing current mode is a no-op.
    sw.force(GiMode::Brixel);
    assert!(sw.poll_switch().is_none());

    // Non-finite / negative samples rejected and counted, and do
    // not break a streak into a switch.
    sw.observe_frame(f32::NAN);
    sw.observe_frame(-1.0);
    sw.observe_frame(f32::INFINITY);
    assert_eq!(sw.rejected_samples(), 3);
    assert!(sw.poll_switch().is_none());
}

#[test]
fn debug_line_contract_is_stable() {
    let sel = select_gi_tier(&request(GiTier::Ultra), &capable(), &GiSceneSize::default());
    let line = sel.debug_snapshot(42, 3).to_debug_line();
    assert!(line.starts_with("gi frame=42 mode=brixel_ssgi tier=ultra pref=brixel "));
    assert!(line.contains("passes=10"));
    assert!(line.contains("over_budget=false override=false switches=3"));
    assert!(line.contains("downgrades=- measured_ms=- cost_source=planning_estimate"));

    let caps = GiDeviceCaps {
        world_gi_supported: false,
        ..capable()
    };
    let sel = select_gi_tier(&request(GiTier::Ultra), &caps, &GiSceneSize::default());
    let line = sel.debug_snapshot(7, 0).to_debug_line();
    assert!(line.contains("mode=ssgi tier=medium"));
    assert!(line.contains("downgrades=world_gi_unsupported measured_ms=-"));
}
