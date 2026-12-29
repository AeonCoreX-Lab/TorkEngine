//! Chunk D contracts: atmosphere frame compositing (reverse-Z
//! linear-depth conversion + tier plan) and the MLAB GPU pass
//! (fragment packing, push layout, tier caps, buffer plan).
//! The lavapipe self-test in `gpu/tork_gpu_selftest.gd`
//! asserts the same numbers against shader readback.

use tork_postfx::atmosphere_gpu::*;
use tork_postfx::mlab::{resolve_pixel, Fragment, MlabParams};
use tork_postfx::mlab_gpu::*;

fn frag(depth: f32, alpha: f32, color: [f32; 3]) -> Fragment {
    Fragment {
        depth,
        alpha,
        color,
    }
}

#[test]
fn reverse_z_conversion_roundtrips_and_sky_sentinel() {
    let (near, far) = (0.1f32, 20_000.0f32);
    // Up to 10 km: beyond ~16 km at this near/far the raw
    // value falls under SKY_RAW_EPSILON and composites as
    // sky by design (far-plane geometry is sky there).
    for depth in [0.1f32, 1.0, 10.0, 400.0, 10_000.0] {
        let raw = linear_m_to_reverse_z(depth, near, far);
        let back = reverse_z_to_linear_m(raw, near, far).unwrap();
        assert!(
            (back - depth).abs() <= depth * 1e-4 + 1e-4,
            "depth {depth} raw {raw} back {back}"
        );
    }
    // Cleared sky and corrupt depth composite as sky.
    assert_eq!(reverse_z_to_linear_m(0.0, near, far), None);
    assert_eq!(reverse_z_to_linear_m(f32::NAN, near, far), None);
    assert_eq!(reverse_z_to_linear_m(f32::INFINITY, near, far), None);
    // Near plane raw is 1.
    assert!((reverse_z_to_linear_m(1.0, near, far).unwrap() - near).abs() < 1e-5);
    // Camera validation refuses nonsense instead of marching it.
    assert!(check_frame_camera(0.1, 400.0).is_ok());
    assert!(check_frame_camera(400.0, 0.1).is_err());
    assert!(check_frame_camera(0.0, 400.0).is_err());
    assert!(check_frame_camera(f32::NAN, 400.0).is_err());
}

#[test]
fn ray_distance_km_centre_offaxis_and_sky() {
    let (near, far) = (0.1f32, 20_000.0f32);
    let raw_10km = linear_m_to_reverse_z(10_000.0, near, far);
    // Centre ray: forward depth is the ray distance (10 km,
    // the aerial fixture distance in the parity test).
    let centre = ray_distance_km(raw_10km, near, far, [0.0, 0.0], 16.0 / 9.0, 0.7673);
    assert!((centre - 10.0).abs() < 0.01, "centre {centre}");
    // Corner ray is longer by the pinhole factor.
    let corner = ray_distance_km(raw_10km, near, far, [1.0, 1.0], 16.0 / 9.0, 0.7673);
    let factor = (1.0f32 + (16.0f32 / 9.0 * 0.7673).powi(2) + 0.7673f32.powi(2)).sqrt();
    assert!((corner - 10.0 * factor).abs() < 0.05, "corner {corner}");
    // Sky sentinel passes through as 0 at any pixel.
    assert_eq!(
        ray_distance_km(0.0, near, far, [0.5, -0.5], 1.0, 0.7673),
        0.0
    );
}

#[test]
fn linear_depth_push_and_composite_tier_plan() {
    let push = LinearDepthPush {
        size: [1920, 1080],
        near: 0.1,
        far: 400.0,
        tan_half_fov: 0.7673,
        aspect: 16.0 / 9.0,
    };
    let bytes = push.pack();
    assert_eq!(bytes.len(), 32);
    let f = |i: usize| f32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
    assert_eq!([f(0), f(1), f(2), f(3)], [1920.0, 1080.0, 0.1, 400.0]);
    assert_eq!(f(6), SKY_RAW_EPSILON);
    assert_eq!(push.dispatch_groups(), [240, 135]);

    // Tier budgets: mobile marches least, desktop keeps the
    // parity step count; buffer math is exact.
    assert_eq!(CompositeTier::Mobile.apply_steps(), 8);
    assert_eq!(CompositeTier::Balanced.apply_steps(), 12);
    assert_eq!(CompositeTier::Desktop.apply_steps(), APPLY_STEPS as u32);
    let plan = composite_plan(1920, 1080, CompositeTier::Mobile).unwrap();
    assert_eq!(plan.groups, [240, 135]);
    assert_eq!(plan.linear_depth_bytes, 1920 * 1080 * 4);
    assert_eq!(plan.work_bytes, 1920 * 1080 * 8);
    assert!(composite_plan(0, 1080, CompositeTier::Mobile).is_err());
    assert_eq!(check_apply_steps(16).unwrap(), 16);
    assert!(check_apply_steps(0).is_err());
    assert!(check_apply_steps(65).is_err());
}

#[test]
fn mlab_fragment_packing_layout_and_validation() {
    let packed = pack_fragments(&[
        (3, 4, frag(2.0, 0.4, [1.0, 0.2, 0.1])),
        (0, 0, frag(6.0, 0.6, [0.1, 0.9, 0.3])),
    ])
    .unwrap();
    assert_eq!(packed.len(), 2 * FRAGMENT_RECORD_BYTES);
    let f = |i: usize| f32::from_le_bytes(packed[i * 4..i * 4 + 4].try_into().unwrap());
    assert_eq!(
        [f(0), f(1), f(2), f(3), f(4), f(5), f(6), f(7)],
        [3.0, 4.0, 2.0, 0.4, 1.0, 0.2, 0.1, 0.0]
    );
    // Corrupt records are refused, never silently dropped.
    assert!(pack_fragments(&[(0, 0, frag(f32::NAN, 0.5, [1.0; 3]))]).is_err());
    assert!(pack_fragments(&[(0, 0, frag(2.0, 0.0, [1.0; 3]))]).is_err());
    assert!(pack_fragments(&[(0, 0, frag(-1.0, 0.5, [1.0; 3]))]).is_err());
    assert!(pack_fragments(&[(0, 0, frag(2.0, 0.5, [f32::INFINITY, 0.0, 0.0]))]).is_err());
    assert_eq!(pack_fragments(&[]).unwrap().len(), 0);
}

#[test]
fn mlab_push_layout_groups_and_tier_plan() {
    let push = MlabPush {
        size: [640, 360],
        mode: MlabMode::Resolve,
        fragment_count: 130,
        near: 0.1,
        far: 1000.0,
        overestimation: 0.25,
    };
    let bytes = push.pack();
    assert_eq!(bytes.len(), 32);
    let f = |i: usize| f32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
    assert_eq!(
        [f(0), f(1), f(2), f(3), f(4), f(5), f(6)],
        [640.0, 360.0, 2.0, 130.0, 0.1, 1000.0, 0.25]
    );
    assert_eq!(push.dispatch_groups(), [3, 1]); // ceil(130/64)
    let clear = MlabPush {
        mode: MlabMode::Clear,
        ..push
    };
    assert_eq!(clear.dispatch_groups(), [3600, 1]); // 640*360/64
    assert_eq!(MlabMode::Composite.as_f32(), 3.0);

    // Tier caps are the mobile budget lever; overflow is
    // reported in the plan, not silently truncated away.
    assert_eq!(MlabTier::Mobile.max_fragments(), 65_536);
    assert!(MlabTier::Mobile.max_fragments() < MlabTier::Balanced.max_fragments());
    assert!(MlabTier::Balanced.max_fragments() < MlabTier::Desktop.max_fragments());
    let params = MlabParams {
        enabled: true,
        ..MlabParams::default()
    };
    let plan = gpu_plan(
        &params,
        1920,
        1080,
        70_000,
        MlabTier::Mobile.max_fragments(),
    )
    .unwrap();
    assert!(plan.overflow);
    assert_eq!(plan.moment_bytes, 1920 * 1080 * 24);
    assert_eq!(plan.accum_bytes, 1920 * 1080 * 12);
    assert_eq!(
        plan.fragment_capacity_bytes,
        65_536 * FRAGMENT_RECORD_BYTES as u64
    );
    assert_eq!(plan.pixel_groups, [32400, 1]); // 1920*1080/64
    let ok = gpu_plan(&params, 640, 360, 12, MlabTier::Mobile.max_fragments()).unwrap();
    assert!(!ok.overflow);
    assert!(gpu_plan(&params, 0, 360, 12, 1024).is_err());
    assert!(gpu_plan(&params, 640, 360, 12, 0).is_err());
}

/// The exact scene the lavapipe MLAB self-test dispatches:
/// pixel 0 = 3 layers (exact vs sorted), pixel 3 = 8 layers
/// (bounded approximation). CPU values locked here; the
/// shader readback asserts against sorted A/B computed in
/// GDScript plus these fixture channels.
#[test]
fn mlab_gpu_fixture_scene_cpu_values() {
    let params = MlabParams {
        enabled: true,
        ..MlabParams::default()
    };
    let bg = [0.9, 0.85, 0.8];
    let three = [
        frag(2.0, 0.4, [1.0, 0.2, 0.1]),
        frag(6.0, 0.6, [0.1, 0.9, 0.3]),
        frag(20.0, 0.3, [0.2, 0.3, 1.0]),
    ];
    let out = resolve_pixel(&params, &three, bg);
    // Sorted-alpha ground truth for the same stack.
    let sorted = [0.6016f32, 0.5684, 0.3544];
    for c in 0..3 {
        assert!(
            (out[c] - sorted[c]).abs() < 2e-3,
            "3-layer ch{c}: {out:?} vs sorted {sorted:?}"
        );
    }
    let eight: Vec<Fragment> = (0..8)
        .map(|i| {
            frag(
                2.0 + i as f32 * 1.7,
                0.25,
                [0.1 + 0.08 * i as f32, 0.7, 0.15],
            )
        })
        .collect();
    let out8 = resolve_pixel(&params, &eight, [0.6, 0.75, 0.9]);
    assert!(
        out8.iter()
            .all(|v| v.is_finite() && *v >= 0.0 && *v <= 1.05),
        "8-layer bounded: {out8:?}"
    );
    // Locked CPU fixture (f64 quadrature); GPU f32 readback
    // asserts within 0.02 of these in the self-test.
    let fixture8 = MLAB_FIXTURE_8;
    for c in 0..3 {
        assert!(
            (out8[c] - fixture8[c]).abs() < 1e-5,
            "8-layer ch{c}: {out8:?} vs fixture {fixture8:?}"
        );
    }
}

const MLAB_FIXTURE_8: [f32; 3] = [0.27614227, 0.6654984, 0.21661887];
