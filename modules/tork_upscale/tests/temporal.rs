//! Temporal accumulation core: reprojection, disocclusion
//! rejection, reactive mask, history clamp, jitter, and the
//! CPU<->GLSL contract.

use tork_upscale::temporal::kernel::{
    corrected_motion_vector, depth_confidence, dilated_sample, lanczos2, linearize_depth,
    rgb_to_ycocg, ycocg_to_rgb,
};
use tork_upscale::temporal::{
    FrameInput, Rgb, TemporalAccumulator, TemporalConfig, TemporalError,
    TemporalPushConstants, TEMPORAL_SHADER_GLSL,
};
use tork_upscale::{
    Backend, CompositorPassDescriptor, DepthConfig, Exposure, JitterSequence, QualityMode,
};

fn descriptor(input: (u32, u32), output: (u32, u32)) -> CompositorPassDescriptor {
    let mut d = CompositorPassDescriptor::for_quality(QualityMode::Quality, output);
    d.input_size = input;
    d
}

fn uniform(size: (u32, u32), color: Rgb) -> Vec<Rgb> {
    vec![color; (size.0 * size.1) as usize]
}

fn const_depth(size: (u32, u32), d: f32) -> Vec<f32> {
    vec![d; (size.0 * size.1) as usize]
}

fn zero_mv(size: (u32, u32)) -> Vec<(f32, f32)> {
    vec![(0.0, 0.0); (size.0 * size.1) as usize]
}

fn accumulator(input: (u32, u32), output: (u32, u32)) -> TemporalAccumulator {
    TemporalAccumulator::from_descriptor(&descriptor(input, output)).unwrap()
}

#[test]
fn kernel_known_values() {
    assert_eq!(lanczos2(0.0), 1.0);
    assert!(lanczos2(1.0).abs() < 1e-6);
    assert!(lanczos2(2.0).abs() < 1e-6);
    assert_eq!(lanczos2(2.5), 0.0);
    // sinc(0.5) * sinc(0.25) = (2/pi) * (sin(pi/4)/(pi/4)).
    assert!((lanczos2(0.5) - 0.573_159_7).abs() < 1e-6);
    assert!((lanczos2(-0.5) - lanczos2(0.5)).abs() < 1e-7);

    let c = [0.8, 0.3, 0.1];
    let back = ycocg_to_rgb(rgb_to_ycocg(c));
    for k in 0..3 {
        assert!((back[k] - c[k]).abs() < 1e-6);
    }

    // Jitter-inclusive motion vectors: true = mv + jitter - prev.
    assert_eq!(
        corrected_motion_vector((1.0, 2.0), (0.25, -0.5), (-0.25, 0.5), true),
        (1.5, 1.0)
    );
    assert_eq!(
        corrected_motion_vector((1.0, 2.0), (0.25, -0.5), (-0.25, 0.5), false),
        (1.0, 2.0)
    );
}

#[test]
fn depth_linearisation_conventions() {
    let rev = DepthConfig {
        inverted: true,
        infinite_far: false,
        near: 0.05,
        far: 4000.0,
    };
    assert!((linearize_depth(1.0, &rev) - 0.05).abs() < 1e-6);
    assert!((linearize_depth(0.0, &rev) - 4000.0).abs() < 1e-3);

    let normal = DepthConfig {
        inverted: false,
        ..rev
    };
    assert!((linearize_depth(0.0, &normal) - 0.05).abs() < 1e-6);
    assert!((linearize_depth(1.0, &normal) - 4000.0).abs() < 1e-3);

    let rev_inf = DepthConfig {
        infinite_far: true,
        ..rev
    };
    assert!((linearize_depth(0.5, &rev_inf) - 0.1).abs() < 1e-6);
    // Sky stays finite so depth ratios are defined.
    assert!(linearize_depth(0.0, &rev_inf).is_finite());
}

#[test]
fn depth_confidence_rejects_disocclusion_not_dolly() {
    let cfg = TemporalConfig::default();
    assert_eq!(depth_confidence(10.0, 10.0, &cfg), 1.0);
    // Camera dolly: same surface 1-5% nearer/farther keeps history.
    assert_eq!(depth_confidence(9.9, 10.0, &cfg), 1.0);
    assert_eq!(depth_confidence(10.1, 10.0, &cfg), 1.0);
    // History from an occluder half the distance: disoccluded.
    assert_eq!(depth_confidence(10.0, 5.0, &cfg), 0.0);
    // History from far background behind a new foreground object.
    assert_eq!(depth_confidence(5.0, 10.0, &cfg), 0.0);
    // Smooth in between, monotone.
    let mid = depth_confidence(10.0, 9.4, &cfg);
    assert!(mid > 0.0 && mid < 1.0);
    assert_eq!(depth_confidence(10.0, 0.0, &cfg), 0.0);
}

#[test]
fn dilation_picks_nearest_depth_and_max_mask() {
    let size = (3, 3);
    let mut depth = const_depth(size, 0.1); // far, reverse-Z
    depth[4] = 0.1;
    depth[5] = 0.9; // near neighbour to the right
    let mut mv = zero_mv(size);
    mv[5] = (5.0, -1.0);
    let mut reactive = vec![0.2f32; 9];
    reactive[5] = 0.7;
    let s = dilated_sample(&depth, &mv, Some(&reactive), None, size, (1, 1), true);
    assert_eq!(s.depth, 0.9);
    assert_eq!(s.motion_vector, (5.0, -1.0));
    assert_eq!(s.reactive, 0.7);
    assert_eq!(s.transparency, 0.0);

    // Normal-Z: nearest is the smallest device depth.
    let mut depth = const_depth(size, 0.9);
    depth[3] = 0.1;
    mv[3] = (-2.0, 0.0);
    let s = dilated_sample(&depth, &mv, None, None, size, (1, 1), false);
    assert_eq!(s.depth, 0.1);
    assert_eq!(s.motion_vector, (-2.0, 0.0));
}

#[test]
fn static_scene_converges_and_weight_caps() {
    let size = (16, 16);
    let mut acc = accumulator(size, size);
    acc.config_mut().max_history_samples = 4.0;
    let desc = descriptor(size, size);
    let color = uniform(size, [0.4, 0.5, 0.6]);
    let depth = const_depth(size, 0.5);
    let mv = zero_mv(size);
    let frame = FrameInput::new(&color, &depth, &mv);

    let stats = acc.process(&desc, &frame).unwrap();
    assert!(stats.history_reset);
    assert_eq!(stats.mean_current_weight, 1.0);
    assert_eq!(stats.history_used_fraction, 0.0);

    let mut stats = stats;
    for _ in 0..9 {
        stats = acc.process(&desc, &frame).unwrap();
    }
    assert!(!stats.history_reset);
    assert_eq!(stats.history_used_fraction, 1.0);
    assert_eq!(stats.disoccluded_fraction, 0.0);
    // Weight capped at max_history_samples; with sample weight
    // 1 (no jitter, 1:1) alpha settles at 1 / (4 + 1).
    assert!(acc.history_weight().iter().all(|w| *w == 4.0));
    assert!((stats.mean_current_weight - 0.2).abs() < 1e-6);
    for px in acc.output() {
        assert!((px[0] - 0.4).abs() < 1e-6);
        assert!((px[1] - 0.5).abs() < 1e-6);
        assert!((px[2] - 0.6).abs() < 1e-6);
    }
    assert_eq!(acc.frames_processed(), 10);
}

#[test]
fn jittered_frames_reconstruct_better_than_one_frame() {
    // 2x upscale of an aliasing diagonal edge. Each frame the
    // render buffer samples the scene at jitter-shifted
    // positions; accumulation over a Halton cycle must beat the
    // single-frame Lanczos upsample against ground truth.
    // (Smooth band-limited patterns are already near-optimal in
    // one Lanczos frame; temporal reconstruction earns its keep
    // on aliasing content like this edge.)
    let input = (32, 32);
    let output = (64, 64);
    let scene = |x: f32, y: f32| -> Rgb {
        let v = if x + y > 63.5 { 0.85 } else { 0.15 };
        [v, v, v]
    };
    let truth: Vec<Rgb> = (0..output.1)
        .flat_map(|y| (0..output.0).map(move |x| scene(x as f32, y as f32)))
        .collect();
    let mse = |img: &[Rgb]| -> f64 {
        img.iter()
            .zip(&truth)
            .map(|(a, b)| (a[0] as f64 - b[0] as f64).powi(2))
            .sum::<f64>()
            / img.len() as f64
    };

    let mut acc = accumulator(input, output);
    let mut jitter = JitterSequence::new(2.0);
    let depth = const_depth(input, 0.5);
    let mv = zero_mv(input);
    let mut first_mse = 0.0;
    for frame_idx in 0..32 {
        let j = jitter.next_offset();
        // Buffer texel (i, j) holds the scene at unjittered
        // render position (i - jx, j - jy); render -> output
        // mapping is ((p + 0.5) * 2 - 0.5).
        let color: Vec<Rgb> = (0..input.1)
            .flat_map(|ty| {
                (0..input.0).map(move |tx| {
                    let ox = ((tx as f32 - j.0) + 0.5) * 2.0 - 0.5;
                    let oy = ((ty as f32 - j.1) + 0.5) * 2.0 - 0.5;
                    scene(ox, oy)
                })
            })
            .collect();
        let mut desc = descriptor(input, output);
        desc.jitter_offset = j;
        acc.process(&desc, &FrameInput::new(&color, &depth, &mv))
            .unwrap();
        if frame_idx == 0 {
            first_mse = mse(acc.output());
        }
    }
    let final_mse = mse(acc.output());
    assert!(
        final_mse < first_mse * 0.6,
        "temporal MSE {final_mse} should beat single-frame {first_mse}"
    );
}

#[test]
fn motion_vectors_reproject_history() {
    // A step edge panning +2 output px/frame, 2x upscale.
    // Correct motion vectors (current -> previous = -1 render
    // px) keep history aligned on the edge; zero vectors smear
    // it across the edge and reconstruction must suffer.
    let input = (32, 16);
    let output = (64, 32);
    let run = |mv_value: (f32, f32)| -> (f64, f32) {
        let mut acc = accumulator(input, output);
        let depth = const_depth(input, 0.5);
        let mv = vec![mv_value; (input.0 * input.1) as usize];
        let mut last_truth = Vec::new();
        for frame_idx in 0..12 {
            let offset = frame_idx as f32 * 2.0;
            let scene = |x: f32| if x - offset > 31.5 { 0.85 } else { 0.15 };
            let color: Vec<Rgb> = (0..input.1)
                .flat_map(|_| {
                    (0..input.0).map(move |tx| {
                        let ox = (tx as f32 + 0.5) * 2.0 - 0.5;
                        let v = scene(ox);
                        [v, v, v]
                    })
                })
                .collect();
            last_truth = (0..output.1)
                .flat_map(|_| {
                    (0..output.0).map(move |x| {
                        let v = scene(x as f32);
                        [v, v, v]
                    })
                })
                .collect::<Vec<Rgb>>();
            let desc = descriptor(input, output);
            acc.process(&desc, &FrameInput::new(&color, &depth, &mv))
                .unwrap();
        }
        let mse = acc
            .output()
            .iter()
            .zip(&last_truth)
            .map(|(a, b)| (a[0] as f64 - b[0] as f64).powi(2))
            .sum::<f64>()
            / acc.output().len() as f64;
        let mean_weight =
            acc.history_weight().iter().sum::<f32>() / acc.history_weight().len() as f32;
        (mse, mean_weight)
    };
    let (good_mse, _good_weight) = run((-1.0, 0.0));
    let (bad_mse, _bad_weight) = run((0.0, 0.0));
    assert!(
        good_mse < bad_mse * 0.7,
        "aligned MSE {good_mse} should beat misaligned {bad_mse}"
    );
}

#[test]
fn disoccluded_history_is_rejected_by_depth() {
    let size = (16, 16);
    let mut acc = accumulator(size, size);
    let desc = descriptor(size, size);
    let mv = zero_mv(size);
    // Frame 1: near red occluder (reverse-Z: high device depth).
    let red = uniform(size, [1.0, 0.0, 0.0]);
    let near = const_depth(size, 0.9);
    acc.process(&desc, &FrameInput::new(&red, &near, &mv)).unwrap();
    acc.process(&desc, &FrameInput::new(&red, &near, &mv)).unwrap();
    // Frame 2: occluder gone, far blue background revealed.
    let blue = uniform(size, [0.0, 0.0, 1.0]);
    let far = const_depth(size, 0.01);
    let stats = acc
        .process(&desc, &FrameInput::new(&blue, &far, &mv))
        .unwrap();
    assert_eq!(stats.disoccluded_fraction, 1.0);
    assert_eq!(stats.mean_current_weight, 1.0);
    for px in acc.output() {
        assert!((px[2] - 1.0).abs() < 1e-6, "no red ghost: {px:?}");
        assert!(px[0].abs() < 1e-6);
    }
    assert!(acc.history_weight().iter().all(|w| *w == 1.0));
}

#[test]
fn history_clamp_kills_stale_shading() {
    // Same depth, same motion, shading flips white -> black.
    // Variance clipping must drag history into the black
    // neighbourhood box instead of leaving a grey ghost.
    let size = (16, 16);
    let mut acc = accumulator(size, size);
    let desc = descriptor(size, size);
    let depth = const_depth(size, 0.5);
    let mv = zero_mv(size);
    let white = uniform(size, [1.0, 1.0, 1.0]);
    for _ in 0..4 {
        acc.process(&desc, &FrameInput::new(&white, &depth, &mv))
            .unwrap();
    }
    let black = uniform(size, [0.0, 0.0, 0.0]);
    acc.process(&desc, &FrameInput::new(&black, &depth, &mv))
        .unwrap();
    for px in acc.output() {
        assert!(px[0] < 0.01 && px[1] < 0.01 && px[2] < 0.01, "{px:?}");
    }
}

#[test]
fn reactive_mask_suppresses_history() {
    // Gradient scene brightening by 0.05: history is plausible
    // (inside/near the clamp box) so without a mask it pulls the
    // result down; a full reactive mask must give current-only.
    let size = (32, 8);
    let gradient = |lift: f32| -> Vec<Rgb> {
        (0..size.1)
            .flat_map(|_| {
                (0..size.0).map(move |x| {
                    let v = 0.1 + x as f32 * 0.02 + lift;
                    [v, v, v]
                })
            })
            .collect()
    };
    let run = |mask_value: Option<f32>| -> (f32, Vec<Rgb>) {
        let mut acc = accumulator(size, size);
        let desc = descriptor(size, size);
        let depth = const_depth(size, 0.5);
        let mv = zero_mv(size);
        let first = gradient(0.0);
        acc.process(&desc, &FrameInput::new(&first, &depth, &mv))
            .unwrap();
        let second = gradient(0.05);
        let mask = mask_value.map(|v| vec![v; (size.0 * size.1) as usize]);
        let mut frame = FrameInput::new(&second, &depth, &mv);
        frame.reactive_mask = mask.as_deref();
        let stats = acc.process(&desc, &frame).unwrap();
        (stats.mean_current_weight, acc.output().to_vec())
    };
    let (alpha_none, out_none) = run(None);
    let (alpha_half, _) = run(Some(0.5));
    let (alpha_full, out_full) = run(Some(1.0));
    assert!(alpha_none < alpha_half && alpha_half < alpha_full);
    assert_eq!(alpha_full, 1.0);
    // Full reactivity: output is exactly the current frame.
    let current = gradient(0.05);
    for (a, b) in out_full.iter().zip(&current) {
        assert!((a[0] - b[0]).abs() < 1e-6);
    }
    // No mask: history visibly pulls the result below current.
    let centre = (4 * size.0 + 16) as usize;
    assert!(out_none[centre][0] < current[centre][0] - 0.005);

    // Transparency mask combines the same way.
    let mut acc = accumulator(size, size);
    let desc = descriptor(size, size);
    let depth = const_depth(size, 0.5);
    let mv = zero_mv(size);
    acc.process(&desc, &FrameInput::new(&gradient(0.0), &depth, &mv))
        .unwrap();
    let mask = vec![1.0f32; (size.0 * size.1) as usize];
    let bright = gradient(0.05);
    let mut frame = FrameInput::new(&bright, &depth, &mv);
    frame.transparency_mask = Some(&mask);
    let stats = acc.process(&desc, &frame).unwrap();
    assert_eq!(stats.mean_current_weight, 1.0);
    assert_eq!(stats.reactive_fraction, 1.0);
}

#[test]
fn reset_and_out_of_bounds_motion_drop_history() {
    let size = (16, 16);
    let mut acc = accumulator(size, size);
    let depth = const_depth(size, 0.5);
    let mv = zero_mv(size);
    let white = uniform(size, [1.0, 1.0, 1.0]);
    let desc = descriptor(size, size);
    acc.process(&desc, &FrameInput::new(&white, &depth, &mv))
        .unwrap();

    // Camera cut: reset flag in the descriptor.
    let black = uniform(size, [0.0, 0.0, 0.0]);
    let mut cut = descriptor(size, size);
    cut.params.reset_history = true;
    let stats = acc
        .process(&cut, &FrameInput::new(&black, &depth, &mv))
        .unwrap();
    assert!(stats.history_reset);
    assert!(acc.output().iter().all(|px| px[0] == 0.0));

    // Motion vectors pointing off-screen: current-only, counted
    // as disoccluded, no wrapping or panic.
    acc.process(&desc, &FrameInput::new(&white, &depth, &mv))
        .unwrap();
    let huge_mv = vec![(1000.0, 0.0); (size.0 * size.1) as usize];
    let stats = acc
        .process(&desc, &FrameInput::new(&black, &depth, &huge_mv))
        .unwrap();
    assert_eq!(stats.disoccluded_fraction, 1.0);
    assert!(acc.output().iter().all(|px| px[0] == 0.0));
}

#[test]
fn manual_exposure_is_normalised_out_of_history() {
    let size = (8, 8);
    let mut acc = accumulator(size, size);
    let depth = const_depth(size, 0.5);
    let mv = zero_mv(size);
    let mut desc = descriptor(size, size);
    desc.params.exposure = Exposure::Manual(1.0);
    let one = uniform(size, [1.0, 1.0, 1.0]);
    acc.process(&desc, &FrameInput::new(&one, &depth, &mv))
        .unwrap();
    // Same scene, pre-exposure doubled: buffer doubles, history
    // (normalised) must not drift, output carries the exposure.
    desc.params.exposure = Exposure::Manual(2.0);
    let two = uniform(size, [2.0, 2.0, 2.0]);
    acc.process(&desc, &FrameInput::new(&two, &depth, &mv))
        .unwrap();
    assert!(acc.history_color().iter().all(|px| (px[0] - 1.0).abs() < 1e-6));
    assert!(acc.output().iter().all(|px| (px[0] - 2.0).abs() < 1e-6));
    assert!(acc.history_weight().iter().all(|w| *w == 2.0));
}

#[test]
fn fsr_is_default_and_xess_is_refused_by_temporal_core() {
    let desc = CompositorPassDescriptor::for_quality(QualityMode::Quality, (1920, 1080));
    assert_eq!(desc.backend, Backend::Fsr31);
    let cfg = TemporalConfig::from_descriptor(&desc).unwrap();
    assert_eq!(cfg.input_size, (1280, 720));
    // Quality ratio 1.5 -> 18 jitter phases -> 18 sample cap.
    assert_eq!(cfg.max_history_samples, 18.0);

    // XeSS without opt-in fails descriptor validation; with
    // opt-in it is a legal descriptor but this FSR-path core
    // still refuses it rather than mislabelling FSR math.
    let mut xess = desc;
    xess.backend = Backend::XeSs;
    assert!(xess.validate().is_err());
    assert_eq!(
        TemporalConfig::from_descriptor(&xess),
        Err(TemporalError::BackendNotFsr)
    );
    xess.xess_opt_in_acknowledged = true;
    assert!(xess.validate().is_ok());
    assert_eq!(
        TemporalConfig::from_descriptor(&xess),
        Err(TemporalError::BackendNotFsr)
    );
}

#[test]
fn validation_rejects_bad_frames_without_touching_history() {
    let size = (8, 8);
    let mut acc = accumulator(size, size);
    let desc = descriptor(size, size);
    let color = uniform(size, [0.5, 0.5, 0.5]);
    let depth = const_depth(size, 0.5);
    let mv = zero_mv(size);
    acc.process(&desc, &FrameInput::new(&color, &depth, &mv))
        .unwrap();
    let before = acc.output().to_vec();

    let short = uniform((4, 4), [0.0; 3]);
    assert_eq!(
        acc.process(&desc, &FrameInput::new(&short, &depth, &mv)),
        Err(TemporalError::ColorLengthMismatch)
    );
    let mut nan_color = color.clone();
    nan_color[0] = [f32::NAN, 0.0, 0.0];
    assert_eq!(
        acc.process(&desc, &FrameInput::new(&nan_color, &depth, &mv)),
        Err(TemporalError::NonFiniteColor)
    );
    let mut bad_depth = depth.clone();
    bad_depth[0] = 1.5;
    assert_eq!(
        acc.process(&desc, &FrameInput::new(&color, &bad_depth, &mv)),
        Err(TemporalError::DepthOutOfRange)
    );
    let mut bad_mv = mv.clone();
    bad_mv[0] = (f32::INFINITY, 0.0);
    assert_eq!(
        acc.process(&desc, &FrameInput::new(&color, &depth, &bad_mv)),
        Err(TemporalError::NonFiniteMotionVector)
    );
    let bad_mask = vec![2.0f32; 64];
    let mut frame = FrameInput::new(&color, &depth, &mv);
    frame.reactive_mask = Some(&bad_mask);
    assert_eq!(
        acc.process(&desc, &frame),
        Err(TemporalError::MaskOutOfRange)
    );
    // History/output untouched by every rejected frame.
    assert_eq!(acc.output(), before.as_slice());
    assert_eq!(acc.frames_processed(), 1);

    // Size mismatch until resize, which resets history.
    let bigger = descriptor((16, 16), (16, 16));
    let color16 = uniform((16, 16), [0.5; 3]);
    let depth16 = const_depth((16, 16), 0.5);
    let mv16 = zero_mv((16, 16));
    assert_eq!(
        acc.process(&bigger, &FrameInput::new(&color16, &depth16, &mv16)),
        Err(TemporalError::SizeMismatch)
    );
    acc.resize((16, 16), (16, 16)).unwrap();
    assert!(!acc.history_valid());
    acc.process(&bigger, &FrameInput::new(&color16, &depth16, &mv16))
        .unwrap();

    // Bad tuning knobs.
    let mut cfg = TemporalConfig::default();
    cfg.clamp_gamma = 0.0;
    assert_eq!(
        TemporalAccumulator::new(cfg).err(),
        Some(TemporalError::BadClampGamma)
    );
    let mut cfg = TemporalConfig::default();
    cfg.depth_near_full_reject_ratio = 0.99;
    cfg.depth_near_start_ratio = 0.98;
    assert_eq!(
        TemporalAccumulator::new(cfg).err(),
        Some(TemporalError::BadDepthRatios)
    );
}

#[test]
fn push_constants_and_shader_contract() {
    assert_eq!(std::mem::size_of::<TemporalPushConstants>(), 96);
    assert_eq!(std::mem::offset_of!(TemporalPushConstants, input_size), 0);
    assert_eq!(std::mem::offset_of!(TemporalPushConstants, output_size), 8);
    assert_eq!(std::mem::offset_of!(TemporalPushConstants, jitter), 16);
    assert_eq!(std::mem::offset_of!(TemporalPushConstants, prev_jitter), 24);
    assert_eq!(
        std::mem::offset_of!(TemporalPushConstants, motion_vector_scale),
        32
    );
    assert_eq!(std::mem::offset_of!(TemporalPushConstants, reactive_scale), 40);
    assert_eq!(std::mem::offset_of!(TemporalPushConstants, exposure), 48);
    assert_eq!(std::mem::offset_of!(TemporalPushConstants, clamp_gamma), 60);
    assert_eq!(
        std::mem::offset_of!(TemporalPushConstants, max_history_samples),
        64
    );
    assert_eq!(std::mem::offset_of!(TemporalPushConstants, flags), 84);

    let size = (1280, 720);
    let out = (1920, 1080);
    let mut desc = descriptor(size, out);
    desc.jitter_offset = (0.25, -0.25);
    let acc = accumulator(size, out);
    let pc = acc.push_constants(&desc);
    // Reverse-Z default, history not yet valid, no reset.
    assert_eq!(pc.flags, tork_upscale::temporal::temporal_flags::DEPTH_INVERTED);
    let bytes = pc.to_bytes();
    assert_eq!(u32::from_le_bytes(bytes[0..4].try_into().unwrap()), 1280);
    assert_eq!(u32::from_le_bytes(bytes[84..88].try_into().unwrap()), pc.flags);

    // Shader: bindings 0..=9, push fields in struct order, and
    // the kernel function names shared with kernel.rs.
    for binding in 0..=9 {
        assert!(
            TEMPORAL_SHADER_GLSL.contains(&format!("binding = {binding}")),
            "missing binding {binding}"
        );
    }
    let fields = [
        "uvec2 input_size",
        "uvec2 output_size",
        "vec2 jitter",
        "vec2 prev_jitter",
        "vec2 motion_vector_scale",
        "float reactive_scale",
        "float transparency_scale",
        "float exposure",
        "float near_plane",
        "float far_plane",
        "float clamp_gamma",
        "float max_history_samples",
        "float depth_near_full_reject_ratio",
        "float depth_near_start_ratio",
        "float depth_far_start_ratio",
        "float depth_far_full_reject_ratio",
        "uint flags",
    ];
    let mut pos = 0usize;
    for field in fields {
        let found = TEMPORAL_SHADER_GLSL[pos..]
            .find(field)
            .unwrap_or_else(|| panic!("shader push field {field} missing/out of order"));
        pos += found + field.len();
    }
    for func in [
        "lanczos2",
        "rgb_to_ycocg",
        "ycocg_to_rgb",
        "linearize_depth",
        "depth_confidence",
        "corrected_motion_vector",
        "upsample_lanczos",
        "dilated_sample",
        "neighbourhood_box",
        "clamp_history",
        "sample_weight",
    ] {
        assert!(TEMPORAL_SHADER_GLSL.contains(func), "missing {func}");
    }
    assert!(TEMPORAL_SHADER_GLSL.contains("local_size_x = 8"));
}
