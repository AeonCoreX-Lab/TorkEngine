use tork_scalability::{
    select_tier, settings_for, ControllerConfig, FsrMode, GpuClass, HardwareProbe, QualityTier,
    TierController, TierSelector,
};

fn probe(vram_mb: u32, ram_mb: u32, cores: u32, class: GpuClass) -> HardwareProbe {
    HardwareProbe {
        vram_mb,
        ram_mb,
        cpu_cores: cores,
        cpu_threads: cores * 2,
        gpu_class: class,
    }
}

// ---- probe / selection ----

#[test]
fn score_composition() {
    let p = probe(8192, 16384, 8, GpuClass::High);
    // 80 base + 16 VRAM + 8 cores + 4 RAM.
    assert_eq!(p.score(), 108.0);
    // Caps: more VRAM/cores/RAM than the caps adds nothing.
    let big = probe(65536, 262144, 64, GpuClass::High);
    assert_eq!(big.score(), 108.0);
    // Unknown machine scores only its class base.
    assert_eq!(HardwareProbe::default().score(), 10.0);
}

#[test]
fn effective_vram_rules() {
    assert_eq!(probe(6144, 16384, 8, GpuClass::Mid).effective_vram_mb(), 6144);
    // Integrated: quarter of system RAM.
    assert_eq!(probe(0, 16384, 8, GpuClass::Integrated).effective_vram_mb(), 4096);
    assert_eq!(HardwareProbe::default().effective_vram_mb(), 0);
}

#[test]
fn tier_selection_by_class() {
    assert_eq!(select_tier(&HardwareProbe::default()), QualityTier::Low);
    assert_eq!(
        select_tier(&probe(4096, 8192, 4, GpuClass::Entry)),
        QualityTier::Medium
    );
    assert_eq!(
        select_tier(&probe(6144, 16384, 6, GpuClass::Mid)),
        QualityTier::High
    );
    assert_eq!(
        select_tier(&probe(16384, 32768, 16, GpuClass::Enthusiast)),
        QualityTier::Ultra
    );
    // Integrated with lots of RAM is still Low: score gate.
    assert_eq!(
        select_tier(&probe(0, 32768, 8, GpuClass::Integrated)),
        QualityTier::Low
    );
}

#[test]
fn vram_gate_caps_fast_gpu() {
    // High-class GPU, Ultra-level score, but only 2 GiB VRAM:
    // capped at Medium by memory.
    let p = probe(2048, 16384, 8, GpuClass::High);
    assert!(p.score() >= QualityTier::Ultra.score_threshold());
    assert_eq!(select_tier(&p), QualityTier::Medium);
}

#[test]
fn tier_stepping_saturates() {
    assert_eq!(QualityTier::Ultra.stepped_up(), QualityTier::Ultra);
    assert_eq!(QualityTier::Low.stepped_down(), QualityTier::Low);
    assert_eq!(QualityTier::Medium.stepped_up(), QualityTier::High);
    assert_eq!(QualityTier::Medium.stepped_down(), QualityTier::Low);
    assert!(QualityTier::Low < QualityTier::Ultra);
}

#[test]
fn selector_hysteresis() {
    // Start Medium (Entry, score 44).
    let mut sel = TierSelector::new(&probe(4096, 8192, 4, GpuClass::Entry), 5.0);
    assert_eq!(sel.current(), QualityTier::Medium);
    // Score 67: raw High, but within margin of the 65 threshold.
    let borderline = probe(6144, 0, 0, GpuClass::Mid);
    assert_eq!(borderline.score(), 67.0);
    assert_eq!(select_tier(&borderline), QualityTier::High);
    assert_eq!(sel.update(&borderline), QualityTier::Medium);
    // Score 72 clears threshold + margin: moves up.
    let clear = probe(6144, 0, 5, GpuClass::Mid);
    assert_eq!(sel.update(&clear), QualityTier::High);
    // Dip to 63 (raw Medium) stays High: inside the margin.
    let dip = probe(4096, 0, 0, GpuClass::Mid);
    assert_eq!(dip.score(), 63.0);
    assert_eq!(sel.update(&dip), QualityTier::High);
    // Real drop to 58 with VRAM intact: moves down.
    let drop = probe(8192, 16384, 8, GpuClass::Entry);
    assert_eq!(drop.score(), 58.0);
    assert_eq!(sel.update(&drop), QualityTier::Medium);
}

#[test]
fn selector_vram_gate_drops_immediately() {
    let mut sel = TierSelector::new(&probe(8192, 16384, 8, GpuClass::High), 5.0);
    assert_eq!(sel.current(), QualityTier::Ultra);
    // Same score class, VRAM gone (eGPU unplugged): immediate drop
    // despite hysteresis.
    let no_vram = probe(2048, 16384, 8, GpuClass::High);
    assert_eq!(sel.update(&no_vram), QualityTier::Medium);
}

// ---- settings matrix ----

#[test]
fn settings_matrix_is_monotone() {
    let tiers = QualityTier::ALL;
    for pair in tiers.windows(2) {
        let (a, b) = (settings_for(pair[0]), settings_for(pair[1]));
        assert!(b.shadow_resolution >= a.shadow_resolution);
        assert!(b.shadow_cascades >= a.shadow_cascades);
        assert!(b.lod_bias > a.lod_bias);
        assert!(b.texture_budget_mb > a.texture_budget_mb);
        assert!(b.anisotropy > a.anisotropy);
        assert!(b.view_distance_scale > a.view_distance_scale);
        assert!(b.particle_scale > a.particle_scale);
        // Higher tier upscales less (render scale closer to 1).
        assert!(b.fsr_mode.render_scale() > a.fsr_mode.render_scale());
        assert!(b.relative_cost() > a.relative_cost());
    }
    assert_eq!(settings_for(QualityTier::Low).relative_cost(), 1.0);
    // Texture budget fits inside the tier's VRAM gate.
    for tier in tiers {
        assert!(
            settings_for(tier).texture_budget_mb <= tier.min_vram_mb().max(512),
            "{tier:?} texture budget exceeds VRAM gate"
        );
    }
}

#[test]
fn fsr_render_scales() {
    assert_eq!(FsrMode::Off.render_scale(), 1.0);
    assert_eq!(FsrMode::Performance.render_scale(), 0.5);
    assert!((FsrMode::Quality.render_scale() - 2.0 / 3.0).abs() < 1e-6);
    assert!(FsrMode::UltraPerformance.render_scale() < FsrMode::Performance.render_scale());
}

// ---- runtime controller ----

fn fast_config() -> ControllerConfig {
    ControllerConfig {
        budget_ms: 16.67,
        ema_alpha: 1.0, // EMA = latest sample: deterministic streaks
        downgrade_frames: 10,
        upgrade_frames: 50,
        cooldown_frames: 20,
        headroom_ratio: 0.7,
        min_tier: QualityTier::Low,
        max_tier: QualityTier::Ultra,
    }
}

fn feed(ctrl: &mut TierController, frame_ms: f32, frames: u32) -> Vec<(QualityTier, QualityTier)> {
    let mut changes = Vec::new();
    for _ in 0..frames {
        if let Some(c) = ctrl.update(frame_ms) {
            changes.push((c.from, c.to));
        }
    }
    changes
}

#[test]
fn controller_downgrades_on_sustained_overrun() {
    let mut ctrl = TierController::new(fast_config(), QualityTier::High);
    // 9 over-budget frames: not yet.
    assert!(feed(&mut ctrl, 25.0, 9).is_empty());
    assert_eq!(ctrl.tier(), QualityTier::High);
    // 10th: step down.
    let changes = feed(&mut ctrl, 25.0, 1);
    assert_eq!(changes, vec![(QualityTier::High, QualityTier::Medium)]);
    // Cooldown: 20 more bad frames change nothing...
    assert!(feed(&mut ctrl, 25.0, 20).is_empty());
    // ...then the next streak steps down again.
    let changes = feed(&mut ctrl, 25.0, 10);
    assert_eq!(changes, vec![(QualityTier::Medium, QualityTier::Low)]);
    // At the floor, further overruns are absorbed silently.
    assert!(feed(&mut ctrl, 25.0, 100).is_empty());
    assert_eq!(ctrl.tier(), QualityTier::Low);
}

#[test]
fn controller_upgrades_only_on_sustained_headroom() {
    let mut ctrl = TierController::new(fast_config(), QualityTier::Low);
    // 8 ms is well under 70% of budget: headroom.
    assert!(feed(&mut ctrl, 8.0, 49).is_empty());
    let changes = feed(&mut ctrl, 8.0, 1);
    assert_eq!(changes, vec![(QualityTier::Low, QualityTier::Medium)]);
    // Dead band (14 ms: under budget, above headroom) never upgrades.
    let mut ctrl = TierController::new(fast_config(), QualityTier::Low);
    assert!(feed(&mut ctrl, 14.0, 500).is_empty());
    assert_eq!(ctrl.tier(), QualityTier::Low);
}

#[test]
fn controller_streak_resets_on_good_frame() {
    let mut ctrl = TierController::new(fast_config(), QualityTier::High);
    feed(&mut ctrl, 25.0, 9);
    feed(&mut ctrl, 10.0, 1); // one good frame breaks the streak
    assert!(feed(&mut ctrl, 25.0, 9).is_empty());
    assert_eq!(ctrl.tier(), QualityTier::High);
}

#[test]
fn controller_bounds_and_user_override() {
    let mut config = fast_config();
    config.min_tier = QualityTier::Medium;
    config.max_tier = QualityTier::High;
    // Initial tier clamps into bounds.
    let mut ctrl = TierController::new(config, QualityTier::Ultra);
    assert_eq!(ctrl.tier(), QualityTier::High);
    feed(&mut ctrl, 25.0, 10);
    assert_eq!(ctrl.tier(), QualityTier::Medium);
    // Floor holds.
    feed(&mut ctrl, 25.0, 200);
    assert_eq!(ctrl.tier(), QualityTier::Medium);
    // User override starts a cooldown: controller does not fight it.
    ctrl.set_tier(QualityTier::High);
    assert!(feed(&mut ctrl, 25.0, 20).is_empty());
    assert_eq!(ctrl.tier(), QualityTier::High);
}

#[test]
fn controller_rejects_bad_samples_and_smooths() {
    let mut ctrl = TierController::new(fast_config(), QualityTier::High);
    assert!(ctrl.update(f32::NAN).is_none());
    assert!(ctrl.update(0.0).is_none());
    assert!(ctrl.update(-5.0).is_none());
    assert_eq!(ctrl.rejected_samples(), 3);
    assert_eq!(ctrl.ema_frame_ms(), None);

    // EMA with alpha 0.5: first sample seeds, then halfway steps.
    let mut config = fast_config();
    config.ema_alpha = 0.5;
    let mut ctrl = TierController::new(config, QualityTier::High);
    ctrl.update(20.0);
    assert_eq!(ctrl.ema_frame_ms(), Some(20.0));
    ctrl.update(10.0);
    assert_eq!(ctrl.ema_frame_ms(), Some(15.0));
}

#[test]
fn controller_config_sanitised() {
    let bad = ControllerConfig {
        budget_ms: f32::NAN,
        ema_alpha: 5.0,
        downgrade_frames: 0,
        upgrade_frames: 0,
        cooldown_frames: 0,
        headroom_ratio: 2.0,
        min_tier: QualityTier::Ultra,
        max_tier: QualityTier::Low,
    };
    let s = bad.sanitised();
    assert!(s.budget_ms > 0.0);
    assert_eq!(s.ema_alpha, 1.0);
    assert_eq!(s.downgrade_frames, 1);
    assert_eq!(s.headroom_ratio, 0.99);
    assert_eq!(s.min_tier, QualityTier::Low);
    assert_eq!(s.max_tier, QualityTier::Ultra);
}
