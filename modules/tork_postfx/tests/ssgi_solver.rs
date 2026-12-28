use tork_postfx::ssgi::SsgiParams;
use tork_postfx::ssgi_solver::{bilateral_denoise, solve, GBuffer, SolverConfig, TemporalAccumulator};

fn scene() -> GBuffer {
    // 32x32: floor at depth 5 facing camera, bright emissive wall
    // strip on the right half closer to camera.
    let (w, h) = (32u32, 32u32);
    let mut color = vec![[0.0f32; 3]; (w * h) as usize];
    let mut depth = vec![5.0f32; (w * h) as usize];
    let normal = vec![[0.0f32, 0.0, 1.0]; (w * h) as usize];
    for y in 0..h {
        for x in 20..w {
            let i = (y * w + x) as usize;
            color[i] = [4.0, 2.0, 0.5];
            depth[i] = 4.6;
        }
    }
    GBuffer::new(w, h, color, depth, normal).unwrap()
}

#[test]
fn bright_wall_bounces_onto_floor() {
    let g = scene();
    let params = SsgiParams { rays_per_pixel: 16, steps_per_ray: 32, radius: 2.0, thickness: 0.6, ..Default::default() };
    let out = solve(&g, &params, &SolverConfig::default(), 0).unwrap();
    // Pixel just left of the wall gathers warm bounce.
    let near = out[(16 * 32 + 18) as usize];
    assert!(near[0] > 0.05, "expected bounce, got {near:?}");
    assert!(near[0] > near[2], "bounce should be warm: {near:?}");
}

#[test]
fn empty_scene_gathers_nothing() {
    let g = GBuffer::new(8, 8, vec![[0.0; 3]; 64], vec![5.0; 64], vec![[0.0, 0.0, 1.0]; 64]).unwrap();
    let out = solve(&g, &SsgiParams::default(), &SolverConfig::default(), 0).unwrap();
    assert!(out.iter().all(|p| p.iter().all(|c| *c == 0.0)));
}

#[test]
fn temporal_accumulation_converges_and_resets() {
    let mut acc = TemporalAccumulator::new(2, 1);
    let frame = [[1.0f32, 0.5, 0.25], [0.0, 0.0, 0.0]];
    let mut last = [0.0f32; 3];
    for _ in 0..60 {
        last = acc.accumulate(&frame, 2, 1, 0.9)[0];
    }
    assert!((last[0] - 1.0).abs() < 0.01);
    acc.reset();
    assert_eq!(acc.frames(), 0);
    let first = acc.accumulate(&frame, 2, 1, 0.9)[0];
    assert_eq!(first, frame[0]);
}

#[test]
fn denoise_preserves_flat_and_rejects_bad_size() {
    let g = scene();
    let img = vec![[0.3f32, 0.3, 0.3]; (32 * 32) as usize];
    let out = bilateral_denoise(&img, &g, 2).unwrap();
    assert!(out.iter().all(|p| (p[0] - 0.3).abs() < 1e-5));
    assert!(bilateral_denoise(&img[..10], &g, 2).is_err());
}

#[test]
fn solver_rejects_invalid_params() {
    let g = scene();
    let bad = SsgiParams { radius: -1.0, ..Default::default() };
    assert!(solve(&g, &bad, &SolverConfig::default(), 0).is_err());
}
#[test]
fn ssgi_gpu_plan_layout_and_validation() {
    use tork_postfx::ssgi_gpu::{CAMERA_UBO_BYTES, DENOISE_PUSH_BYTES, SSGI_PUSH_BYTES};
    use tork_postfx::{SsgiDescriptor, SsgiGpuPlan, SsgiParams};
    let descriptor = SsgiDescriptor::new(SsgiParams::default(), 1920, 1080, 3).unwrap();
    let plan = SsgiGpuPlan::new(descriptor, 0.1, 400.0, true, 0.0).unwrap();
    assert_eq!(plan.trace_size(), (960, 540));
    assert_eq!(plan.raymarch_groups(), (120, 68, 1));
    assert_eq!(plan.denoise_groups(), (120, 68, 1));
    assert_eq!(plan.history_texture_bytes(), 960 * 540 * 8);
    let push = plan.push_constants();
    assert_eq!(push.to_bytes().len(), SSGI_PUSH_BYTES);
    assert_eq!(push.temporal_weight, 0.9);
    assert_eq!(push.has_normal_texture, 1.0);
    assert_eq!(
        plan.denoise_push_constants(0.5).to_bytes().len(),
        DENOISE_PUSH_BYTES
    );
    assert_eq!(CAMERA_UBO_BYTES, 64);
    // First frame resets history through the push constants.
    let first = SsgiDescriptor::new(SsgiParams::default(), 640, 480, 0).unwrap();
    let first_plan = SsgiGpuPlan::new(first, 0.1, 100.0, false, 0.0).unwrap();
    assert_eq!(first_plan.push_constants().temporal_weight, 0.0);
    assert_eq!(first_plan.push_constants().reset_history, 1.0);
    // Bad camera planes rejected.
    assert!(SsgiGpuPlan::new(descriptor, 0.0, 100.0, false, 0.0).is_err());
    assert!(SsgiGpuPlan::new(descriptor, 1.0, 0.5, false, 0.0).is_err());
    assert!(SsgiGpuPlan::new(descriptor, 0.1, 100.0, false, -1.0).is_err());
}
