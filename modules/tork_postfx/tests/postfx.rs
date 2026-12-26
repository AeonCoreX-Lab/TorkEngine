use tork_postfx::cas::{cas_pixel, sharpen};
use tork_postfx::{
    compute_occlusion, trace_pixel, CameraParams, CasError, CasParams, ContactShadowError,
    ContactShadowParams, DepthBuffer, SsgiDescriptor, SsgiError, SsgiParams,
};

// ---- contact shadows ----

const W: u32 = 64;
const H: u32 = 64;

fn camera() -> CameraParams {
    CameraParams::new(60f32.to_radians(), 1.0).unwrap()
}

fn params() -> ContactShadowParams {
    ContactShadowParams {
        max_distance: 4.0,
        step_count: 64,
        thickness: 1.0,
        intensity: 1.0,
        bias: 0.01,
    }
}

/// Wall at depth 10 with a closer block (depth 9) at columns 40..50.
fn wall_with_block() -> Vec<f32> {
    let mut d = vec![10.0f32; (W * H) as usize];
    for y in 0..H {
        for x in 40..50 {
            d[(y * W + x) as usize] = 9.0;
        }
    }
    d
}

#[test]
fn contact_shadow_occluder_blocks_light() {
    let depth = wall_with_block();
    let buf = DepthBuffer::new(&depth, W, H).unwrap();
    // Light to the right and slightly toward the camera: the block
    // at columns 40..50 shadows the wall pixel at column 30.
    let occ = trace_pixel(&buf, &camera(), &params(), [1.0, 0.0, -0.2], 30, 32).unwrap();
    assert!(occ > 0.0, "expected shadow, got {occ}");
    // Light from the left: nothing between pixel and light.
    let occ = trace_pixel(&buf, &camera(), &params(), [-1.0, 0.0, -0.2], 30, 32).unwrap();
    assert_eq!(occ, 0.0);
}

#[test]
fn contact_shadow_falloff_with_distance() {
    let depth = wall_with_block();
    let buf = DepthBuffer::new(&depth, W, H).unwrap();
    let near = trace_pixel(&buf, &camera(), &params(), [1.0, 0.0, -0.2], 38, 32).unwrap();
    let far = trace_pixel(&buf, &camera(), &params(), [1.0, 0.0, -0.2], 20, 32).unwrap();
    assert!(near > far, "near {near} should exceed far {far}");
    assert!(far > 0.0);
    assert!(near <= 1.0);
}

#[test]
fn contact_shadow_flat_wall_and_self() {
    let depth = vec![10.0f32; (W * H) as usize];
    let buf = DepthBuffer::new(&depth, W, H).unwrap();
    // Light toward camera over a flat wall: no self-shadowing.
    let occ = trace_pixel(&buf, &camera(), &params(), [0.3, 0.5, -1.0], 32, 32).unwrap();
    assert_eq!(occ, 0.0);
    // Pixel on the occluder block itself is not shadowed by itself.
    let depth = wall_with_block();
    let buf = DepthBuffer::new(&depth, W, H).unwrap();
    let occ = trace_pixel(&buf, &camera(), &params(), [1.0, 0.0, -0.2], 45, 32).unwrap();
    assert_eq!(occ, 0.0);
}

#[test]
fn contact_shadow_background_never_occludes() {
    // Sky (infinity) where the block was: ray passes through.
    let mut depth = vec![10.0f32; (W * H) as usize];
    for y in 0..H {
        for x in 40..50 {
            depth[(y * W + x) as usize] = f32::INFINITY;
        }
    }
    // Background pixel itself reports no occlusion.
    depth[(32 * W + 10) as usize] = f32::INFINITY;
    let buf = DepthBuffer::new(&depth, W, H).unwrap();
    assert_eq!(
        trace_pixel(&buf, &camera(), &params(), [1.0, 0.0, -0.2], 30, 32).unwrap(),
        0.0
    );
    assert_eq!(
        trace_pixel(&buf, &camera(), &params(), [1.0, 0.0, -0.2], 10, 32).unwrap(),
        0.0
    );
    // Out-of-bounds pixel is lit, not a panic.
    assert_eq!(
        trace_pixel(&buf, &camera(), &params(), [1.0, 0.0, -0.2], 999, 32).unwrap(),
        0.0
    );
}

#[test]
fn contact_shadow_intensity_scales() {
    let depth = wall_with_block();
    let buf = DepthBuffer::new(&depth, W, H).unwrap();
    let full = trace_pixel(&buf, &camera(), &params(), [1.0, 0.0, -0.2], 38, 32).unwrap();
    let mut p = params();
    p.intensity = 0.5;
    let half = trace_pixel(&buf, &camera(), &p, [1.0, 0.0, -0.2], 38, 32).unwrap();
    assert!((half - full * 0.5).abs() < 1e-6);
}

#[test]
fn contact_shadow_validation() {
    let mut p = params();
    p.max_distance = 0.0;
    assert!(matches!(
        p.validate(),
        Err(ContactShadowError::InvalidParam {
            field: "max_distance",
            ..
        })
    ));
    let mut p = params();
    p.intensity = 1.5;
    assert!(p.validate().is_err());
    let mut p = params();
    p.step_count = 0;
    assert_eq!(p.validate(), Err(ContactShadowError::InvalidStepCount(0)));
    let mut p = params();
    p.bias = -0.1;
    assert!(p.validate().is_err());
    assert!(ContactShadowParams::default().validate().is_ok());

    let depth = wall_with_block();
    let buf = DepthBuffer::new(&depth, W, H).unwrap();
    assert_eq!(
        trace_pixel(&buf, &camera(), &params(), [0.0, 0.0, 0.0], 1, 1),
        Err(ContactShadowError::InvalidLightDirection)
    );
    assert!(DepthBuffer::new(&depth[..10], W, H).is_err());
    assert!(CameraParams::new(0.0, 1.0).is_err());
    assert!(CameraParams::new(1.0, -1.0).is_err());
}

#[test]
fn compute_occlusion_full_buffer() {
    let depth = wall_with_block();
    let buf = DepthBuffer::new(&depth, W, H).unwrap();
    let occ = compute_occlusion(&buf, &camera(), &params(), [1.0, 0.0, -0.2]).unwrap();
    assert_eq!(occ.len(), (W * H) as usize);
    assert!(occ.iter().all(|v| (0.0..=1.0).contains(v)));
    assert!(occ.iter().any(|&v| v > 0.0), "some pixels shadowed");
    assert!(occ.iter().any(|&v| v == 0.0), "some pixels lit");
}

#[test]
fn camera_reconstruct_project_round_trip() {
    let cam = camera();
    let p = cam.reconstruct(20, 40, W, H, 7.5);
    assert_eq!(p[2], 7.5);
    let (fx, fy) = cam.project(p, W, H).unwrap();
    assert!((fx - 20.5).abs() < 1e-3);
    assert!((fy - 40.5).abs() < 1e-3);
    assert!(cam.project([0.0, 0.0, -1.0], W, H).is_none());
}

// ---- CAS ----

#[test]
fn cas_flat_image_unchanged() {
    let img = vec![[0.3f32, 0.6, 0.9]; 25];
    let out = sharpen(&img, 5, 5, &CasParams::new(1.0).unwrap()).unwrap();
    // Identity up to float error (the weight division amplifies it
    // slightly; exact bit-equality is not a CAS property).
    for (o, i) in out.iter().zip(img.iter()) {
        for ch in 0..3 {
            assert!((o[ch] - i[ch]).abs() < 1e-5, "{o:?} vs {i:?}");
        }
    }
}

#[test]
fn cas_step_edge_contrast_increases() {
    // 8x4, left half 0.4, right half 0.6.
    let mut img = vec![[0.4f32; 3]; 32];
    for y in 0..4 {
        for x in 4..8 {
            img[y * 8 + x] = [0.6; 3];
        }
    }
    let out = sharpen(&img, 8, 4, &CasParams::new(0.8).unwrap()).unwrap();
    let left_edge = out[1 * 8 + 3][0];
    let right_edge = out[1 * 8 + 4][0];
    assert!(left_edge < 0.4, "dark side darkens: {left_edge}");
    assert!(right_edge > 0.6, "bright side brightens: {right_edge}");
    // Far from the edge, flat areas stay put.
    assert!((out[1 * 8][0] - 0.4).abs() < 1e-6);
    assert!((out[1 * 8 + 7][0] - 0.6).abs() < 1e-6);
}

#[test]
fn cas_extreme_edge_stays_in_range() {
    let mut img = vec![[0.0f32; 3]; 16];
    for y in 0..4 {
        for x in 2..4 {
            img[y * 4 + x] = [1.0; 3];
        }
    }
    let out = sharpen(&img, 4, 4, &CasParams::new(1.0).unwrap()).unwrap();
    assert!(out.iter().flatten().all(|v| (0.0..=1.0).contains(v)));
}

#[test]
fn cas_linear_ramp_centre_unchanged() {
    // Cross average equals the centre on a linear ramp, so CAS is
    // the identity there regardless of weight.
    let n: [[f32; 3]; 9] = std::array::from_fn(|i| {
        let v = 0.1 + 0.05 * (i % 3) as f32 + 0.02 * (i / 3) as f32;
        [v; 3]
    });
    let out = cas_pixel(&n, &CasParams::new(1.0).unwrap());
    assert!((out[0] - n[4][0]).abs() < 1e-6, "{out:?} vs {:?}", n[4]);
}

#[test]
fn cas_sharpness_monotonic_and_validated() {
    assert_eq!(CasParams::new(0.0).unwrap().peak(), -0.125);
    assert_eq!(CasParams::new(1.0).unwrap().peak(), -0.2);
    assert_eq!(CasParams::new(-0.1), Err(CasError::InvalidSharpness(-0.1)));
    assert!(CasParams::new(1.1).is_err());
    assert!(CasParams::new(f32::NAN).is_err());

    // Stronger sharpness => stronger edge effect.
    let mut img = vec![[0.4f32; 3]; 32];
    for y in 0..4 {
        for x in 4..8 {
            img[y * 8 + x] = [0.6; 3];
        }
    }
    let gentle = sharpen(&img, 8, 4, &CasParams::new(0.0).unwrap()).unwrap();
    let strong = sharpen(&img, 8, 4, &CasParams::new(1.0).unwrap()).unwrap();
    assert!(strong[1 * 8 + 4][0] > gentle[1 * 8 + 4][0]);
    assert!(gentle[1 * 8 + 4][0] > 0.6);
}

#[test]
fn cas_nan_pixel_does_not_poison() {
    let mut img = vec![[0.5f32; 3]; 9];
    img[4] = [f32::NAN; 3];
    let out = sharpen(&img, 3, 3, &CasParams::new(0.5).unwrap()).unwrap();
    assert!(out.iter().flatten().all(|v| v.is_finite()));
    assert!(sharpen(&img[..8], 3, 3, &CasParams::new(0.5).unwrap()).is_err());
    assert_eq!(
        sharpen(&[], 0, 0, &CasParams::new(0.5).unwrap()).unwrap().len(),
        0
    );
}

// ---- SSGI ----

#[test]
fn ssgi_default_params_valid() {
    let p = SsgiParams::default();
    assert!(p.validate().is_ok());
    assert!((p.history_frames() - 10.0).abs() < 1e-4);
    assert_eq!(p.trace_size(1920, 1080), (960, 540));
    let mut full = p;
    full.half_resolution = false;
    assert_eq!(full.trace_size(1920, 1080), (1920, 1080));
    // Odd sizes round up, never to zero.
    assert_eq!(p.trace_size(1, 1), (1, 1));
    assert_eq!(p.trace_size(1919, 1079), (960, 540));
}

#[test]
fn ssgi_validation_rejects_bad_params() {
    let base = SsgiParams::default();
    let mut p = base;
    p.radius = 0.0;
    assert!(matches!(
        p.validate(),
        Err(SsgiError::InvalidParam { field: "radius", .. })
    ));
    let mut p = base;
    p.temporal_weight = 1.0; // history would never decay
    assert!(p.validate().is_err());
    let mut p = base;
    p.rays_per_pixel = 0;
    assert!(matches!(
        p.validate(),
        Err(SsgiError::InvalidCount {
            field: "rays_per_pixel",
            ..
        })
    ));
    let mut p = base;
    p.steps_per_ray = 10_000;
    assert!(p.validate().is_err());
    let mut p = base;
    p.intensity = -1.0;
    assert!(p.validate().is_err());
}

#[test]
fn ssgi_descriptor_dispatch_math() {
    let d = SsgiDescriptor::new(SsgiParams::default(), 1920, 1080, 5).unwrap();
    assert_eq!(d.trace_size(), (960, 540));
    assert_eq!(d.workgroups(), (120, 68, 1)); // ceil(540/8) = 68
    assert_eq!(d.total_rays(), 960 * 540 * 4);
    assert!(!d.reset_history);
    let pc = d.push_constants();
    assert_eq!(pc.frame_index, 5);
    assert_eq!(pc.temporal_weight, 0.9);
    assert_eq!(pc.rays_per_pixel, 4);

    // Frame 0 resets history: temporal weight forced to 0 once.
    let d0 = SsgiDescriptor::new(SsgiParams::default(), 1920, 1080, 0).unwrap();
    assert!(d0.reset_history);
    assert_eq!(d0.push_constants().temporal_weight, 0.0);

    assert!(matches!(
        SsgiDescriptor::new(SsgiParams::default(), 0, 1080, 0),
        Err(SsgiError::InvalidSize { .. })
    ));
}

#[test]
fn ssgi_push_constants_layout() {
    // 4 floats + 4 u32 = 32 bytes, no padding surprises.
    assert_eq!(
        std::mem::size_of::<tork_postfx::ssgi::SsgiPushConstants>(),
        32
    );
}
