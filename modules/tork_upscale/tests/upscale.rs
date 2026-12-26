use tork_upscale::{
    phase_count, radical_inverse, Backend, CallbackStage, CompositorPassDescriptor,
    DescriptorError, DrsConfig, DrsConfigError, DynamicResolution, Exposure, JitterSequence,
    ParamError, QualityMode, UpscaleParams,
};

#[test]
fn quality_mode_scales_match_amd_factors() {
    assert_eq!(QualityMode::NativeAa.upscale_factor(), 1.0);
    assert_eq!(QualityMode::Quality.upscale_factor(), 1.5);
    assert_eq!(QualityMode::Balanced.upscale_factor(), 1.7);
    assert_eq!(QualityMode::Performance.upscale_factor(), 2.0);
    assert_eq!(QualityMode::UltraPerformance.upscale_factor(), 3.0);
    assert!((QualityMode::Quality.render_scale() - 2.0 / 3.0).abs() < 1e-6);
    assert!((QualityMode::Performance.pixel_fraction() - 0.25).abs() < 1e-6);
    // Strictly decreasing quality order.
    let scales: Vec<f32> = QualityMode::ALL.iter().map(|m| m.render_scale()).collect();
    assert!(scales.windows(2).all(|w| w[0] > w[1]));
}

#[test]
fn render_sizes_at_1080p_and_4k() {
    assert_eq!(QualityMode::NativeAa.render_size((1920, 1080)), (1920, 1080));
    assert_eq!(QualityMode::Quality.render_size((1920, 1080)), (1280, 720));
    assert_eq!(QualityMode::Performance.render_size((1920, 1080)), (960, 540));
    assert_eq!(
        QualityMode::UltraPerformance.render_size((3840, 2160)),
        (1280, 720)
    );
    // Balanced 1080p: 1920/1.7 = 1129.4, 1080/1.7 = 635.3.
    assert_eq!(QualityMode::Balanced.render_size((1920, 1080)), (1129, 635));
    // Never zero, even for a degenerate display size.
    assert_eq!(QualityMode::UltraPerformance.render_size((2, 2)), (1, 1));
}

#[test]
fn quality_mode_names_round_trip() {
    for mode in QualityMode::ALL {
        assert_eq!(QualityMode::from_name(mode.name()), Some(mode));
    }
    assert_eq!(QualityMode::from_name("ultra"), None);
    assert_eq!(QualityMode::default(), QualityMode::Quality);
}

#[test]
fn halton_radical_inverse_known_values() {
    assert_eq!(radical_inverse(0, 2), 0.0);
    assert_eq!(radical_inverse(1, 2), 0.5);
    assert_eq!(radical_inverse(2, 2), 0.25);
    assert_eq!(radical_inverse(3, 2), 0.75);
    assert!((radical_inverse(1, 3) - 1.0 / 3.0).abs() < 1e-6);
    assert!((radical_inverse(4, 3) - 4.0 / 9.0).abs() < 1e-6);
}

#[test]
fn jitter_phase_count_follows_amd_guidance() {
    assert_eq!(phase_count(1.0), 8); // Native AA
    assert_eq!(phase_count(1.5), 18); // Quality
    assert_eq!(phase_count(2.0), 32); // Performance
    assert_eq!(phase_count(3.0), 64); // Ultra Performance, clamped from 72
    assert_eq!(phase_count(f32::NAN), 1);
    assert_eq!(phase_count(0.0), 1);
}

#[test]
fn jitter_offsets_stay_in_half_pixel_and_repeat() {
    let mut seq = JitterSequence::new(1.5);
    let first: Vec<(f32, f32)> = (0..seq.phases()).map(|_| seq.next_offset()).collect();
    for (x, y) in &first {
        assert!((-0.5..0.5).contains(x) && (-0.5..0.5).contains(y));
    }
    // Sequence repeats after one phase cycle; reset restarts it.
    let second: Vec<(f32, f32)> = (0..seq.phases()).map(|_| seq.next_offset()).collect();
    assert_eq!(first, second);
    seq.reset();
    assert_eq!(seq.frame(), 0);
    assert_eq!(seq.next_offset(), first[0]);
    // First frame is off-centre (Halton index 1, not 0).
    assert_ne!(first[0], (0.0, 0.0));
}

fn drs() -> DynamicResolution {
    DynamicResolution::new(DrsConfig::default(), QualityMode::Quality.render_scale()).unwrap()
}

#[test]
fn drs_holds_scale_inside_hysteresis_band() {
    let mut d = drs();
    // 16.67 ms budget ±5% => [15.83, 17.5]. Feed inside the band.
    for _ in 0..200 {
        let decision = d.update(16.9);
        assert!(!decision.changed);
    }
    assert_eq!(d.adjustments(), 0);
}

#[test]
fn drs_scales_down_under_load_and_respects_cooldown() {
    let mut d = drs();
    let start = d.scale();
    // Sustained 25 ms frames: well over budget.
    let mut changes = Vec::new();
    for frame in 0..200 {
        let decision = d.update(25.0);
        if decision.changed {
            changes.push((frame, decision.scale));
        }
    }
    assert!(!changes.is_empty(), "DRS never reacted to overload");
    assert!(d.scale() < start);
    // Cooldown 30: adjustments are at least 31 frames apart.
    for w in changes.windows(2) {
        assert!(w[1].0 - w[0].0 >= 31, "adjustments too close: {changes:?}");
    }
    // Each step bounded by max_step (0.05).
    let mut prev = start;
    for (_, scale) in &changes {
        assert!((scale - prev).abs() <= 0.05 + 1e-6);
        prev = *scale;
    }
}

#[test]
fn drs_scales_up_when_fast_and_clamps_at_bounds() {
    let mut d = drs();
    for _ in 0..3000 {
        d.update(8.0); // lots of headroom
    }
    assert_eq!(d.scale(), 1.0, "must clamp at max_scale");

    let mut d = drs();
    for _ in 0..5000 {
        d.update(40.0); // hopeless overload
    }
    assert_eq!(d.scale(), DrsConfig::default().min_scale);
}

#[test]
fn drs_ignores_bad_samples_and_bad_configs() {
    let mut d = drs();
    for bad in [f32::NAN, f32::INFINITY, 0.0, -3.0] {
        assert!(!d.update(bad).changed);
    }
    assert_eq!(d.rejected_samples(), 4);
    assert_eq!(d.ema_frame_ms(), None);

    let mut cfg = DrsConfig::default();
    cfg.min_scale = 0.9;
    cfg.max_scale = 0.5;
    assert_eq!(
        DynamicResolution::new(cfg, 0.7).unwrap_err(),
        DrsConfigError::BadScaleBounds
    );
    let mut cfg = DrsConfig::default();
    cfg.target_frame_ms = 0.0;
    assert_eq!(
        DynamicResolution::new(cfg, 0.7).unwrap_err(),
        DrsConfigError::BadTargetFrameMs
    );
}

#[test]
fn drs_set_scale_clamps_and_cools_down() {
    let mut d = drs();
    d.set_scale(2.0);
    assert_eq!(d.scale(), 1.0);
    // Immediately after an explicit set, overload must not fight it
    // until the cooldown expires.
    for _ in 0..30 {
        assert!(!d.update(30.0).changed);
    }
}

#[test]
fn params_validation_catches_each_bad_field() {
    assert!(UpscaleParams::default().validate().is_ok());

    let mut p = UpscaleParams::default();
    p.sharpness = 1.5;
    assert_eq!(p.validate(), Err(ParamError::SharpnessOutOfRange));
    p = UpscaleParams::default();
    p.reactive_mask_scale = f32::NAN;
    assert_eq!(p.validate(), Err(ParamError::ReactiveMaskScaleOutOfRange));
    p = UpscaleParams::default();
    p.transparency_composition_scale = -0.1;
    assert_eq!(p.validate(), Err(ParamError::TransparencyScaleOutOfRange));
    p = UpscaleParams::default();
    p.exposure = Exposure::Manual(0.0);
    assert_eq!(p.validate(), Err(ParamError::BadExposure));
    p = UpscaleParams::default();
    p.motion_vector_scale = (0.0, 1080.0);
    assert_eq!(p.validate(), Err(ParamError::BadMotionVectorScale));
    p = UpscaleParams::default();
    p.depth.near = -0.05;
    assert_eq!(p.validate(), Err(ParamError::BadNearPlane));
    p = UpscaleParams::default();
    p.depth.far = p.depth.near;
    assert_eq!(p.validate(), Err(ParamError::BadFarPlane));
    // Infinite far makes the far value irrelevant.
    p.depth.infinite_far = true;
    assert!(p.validate().is_ok());
    p = UpscaleParams::default();
    p.camera_fov_y_degrees = 180.0;
    assert_eq!(p.validate(), Err(ParamError::BadFieldOfView));
}

#[test]
fn descriptor_defaults_are_fsr_post_transparent_with_motion_vectors() {
    let pass = CompositorPassDescriptor::for_quality(QualityMode::Quality, (1920, 1080));
    assert_eq!(pass.backend, Backend::Fsr31);
    assert_eq!(pass.stage, CallbackStage::PostTransparent);
    assert_eq!(pass.stage.godot_value(), 4);
    assert!(pass.needs_motion_vectors);
    assert_eq!(pass.input_size, (1280, 720));
    assert!((pass.godot_scaling_3d_scale() - 2.0 / 3.0).abs() < 0.001);
    assert_eq!(pass.godot_fsr_sharpness(), 0.2);
    assert!(pass.validate().is_ok());
    // Every quality mode validates at common display sizes,
    // including an odd one where rounding bites.
    for mode in QualityMode::ALL {
        for size in [(1920, 1080), (3840, 2160), (1366, 768), (800, 600)] {
            let pass = CompositorPassDescriptor::for_quality(mode, size);
            assert!(pass.validate().is_ok(), "{mode:?} at {size:?}");
        }
    }
}

#[test]
fn xess_is_never_a_default_and_needs_explicit_opt_in() {
    assert_eq!(Backend::default(), Backend::Fsr31);
    assert!(Backend::Fsr31.allowed_by_default());
    assert!(!Backend::XeSs.allowed_by_default());

    let mut pass = CompositorPassDescriptor::for_quality(QualityMode::Quality, (1920, 1080));
    pass.backend = Backend::XeSs;
    assert_eq!(pass.validate(), Err(DescriptorError::XeSsWithoutOptIn));
    pass.xess_opt_in_acknowledged = true;
    assert!(pass.validate().is_ok());
}

#[test]
fn descriptor_validation_catches_geometry_and_jitter_errors() {
    let mut pass = CompositorPassDescriptor::for_quality(QualityMode::Quality, (1920, 1080));
    pass.input_size = (0, 720);
    assert_eq!(pass.validate(), Err(DescriptorError::ZeroInputSize));

    let mut pass = CompositorPassDescriptor::for_quality(QualityMode::Quality, (1920, 1080));
    pass.input_size = (2560, 1440);
    assert_eq!(pass.validate(), Err(DescriptorError::InputExceedsOutput));

    // Performance-sized input claiming to be Quality.
    let mut pass = CompositorPassDescriptor::for_quality(QualityMode::Quality, (1920, 1080));
    pass.input_size = (960, 540);
    assert_eq!(pass.validate(), Err(DescriptorError::RatioMismatch));
    // ...but DRS may legitimately move the scale there.
    assert!(pass.validate_with_scale(0.5).is_ok());

    let mut pass = CompositorPassDescriptor::for_quality(QualityMode::Quality, (1920, 1080));
    pass.jitter_offset = (0.5, 0.0); // half-open interval: 0.5 is out
    assert_eq!(pass.validate(), Err(DescriptorError::JitterOutOfRange));

    let mut pass = CompositorPassDescriptor::for_quality(QualityMode::Quality, (1920, 1080));
    pass.needs_motion_vectors = false;
    assert_eq!(pass.validate(), Err(DescriptorError::MotionVectorsRequired));

    let mut pass = CompositorPassDescriptor::for_quality(QualityMode::Quality, (1920, 1080));
    pass.params.sharpness = 2.0;
    assert_eq!(
        pass.validate(),
        Err(DescriptorError::Params(ParamError::SharpnessOutOfRange))
    );
}

#[test]
fn push_constants_layout_is_stable() {
    let mut pass = CompositorPassDescriptor::for_quality(QualityMode::Quality, (1920, 1080));
    pass.jitter_offset = (0.25, -0.25);
    pass.params.motion_vector_scale = (1280.0, 720.0);
    pass.params.reset_history = true;
    let pc = pass.push_constants();
    assert_eq!(pc.len(), 16);
    assert_eq!(&pc[0..4], &[1280.0, 720.0, 1920.0, 1080.0]);
    assert_eq!(&pc[4..6], &[0.25, -0.25]);
    assert_eq!(pc[6], 0.2); // sharpness
    assert_eq!(pc[8], 0.0); // auto exposure
    assert_eq!(&pc[9..11], &[1280.0, 720.0]);
    assert_eq!(pc[15], 3.0); // reset bit + inverted-depth bit
}
