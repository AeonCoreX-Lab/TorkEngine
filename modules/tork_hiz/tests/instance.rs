//! CPU-reference tests for the instance culling pipeline. The
//! lavapipe self-test (`INSTANCING_SELFTEST`) asserts the GPU
//! chain reproduces the same visible set for the same scene
//! shape; these tests pin the reference itself.

use tork_hiz::{
    cull_instances, pack_instances, upload_ranges, Aabb, CullBudget, CullMode, CullParams,
    DepthPyramid, FrustumPlanes, GpuInstance, Mat4, Vec3, FLAG_DISABLED, FLAG_NO_CULL,
    FLAG_NO_OCCLUSION,
};

fn inst(min: [f32; 3], max: [f32; 3], flags: u32, id: u32) -> GpuInstance {
    GpuInstance::new(
        Aabb::new(
            Vec3::new(min[0], min[1], min[2]),
            Vec3::new(max[0], max[1], max[2]),
        ),
        flags,
        36,
        id * 36,
        0,
        1,
        [id, 7, 3, id],
    )
}

/// Camera at origin looking down -Z, 90-degree fov, near 0.1 far 100.
fn vp() -> Mat4 {
    Mat4::perspective_vulkan(std::f32::consts::FRAC_PI_2, 1.0, 0.1, 100.0).unwrap()
}

fn params(mode: CullMode) -> CullParams {
    let mut p = CullParams::new(vp(), (64, 64), CullBudget::DESKTOP);
    p.mode = mode;
    p
}

#[test]
fn frustum_planes_contain_centre_reject_sides() {
    let f = FrustumPlanes::from_view_proj(&vp());
    assert!(f.aabb_visible([-0.5, -0.5, -6.0], [0.5, 0.5, -5.0]));
    // Far left / right / above / behind / beyond far.
    assert!(!f.aabb_visible([-60.0, -0.5, -6.0], [-50.0, 0.5, -5.0]));
    assert!(!f.aabb_visible([50.0, -0.5, -6.0], [60.0, 0.5, -5.0]));
    assert!(!f.aabb_visible([-0.5, 50.0, -6.0], [0.5, 60.0, -5.0]));
    assert!(!f.aabb_visible([-0.5, -0.5, 5.0], [0.5, 0.5, 6.0]));
    assert!(!f.aabb_visible([-0.5, -0.5, -300.0], [0.5, 0.5, -200.0]));
    // Straddling a plane stays visible (conservative).
    assert!(f.aabb_visible([-10.0, -0.5, -6.0], [0.5, 0.5, -5.0]));
    // Non-finite bounds never cull.
    assert!(f.aabb_visible([f32::NAN, 0.0, -5.0], [1.0, 1.0, -4.0]));
    assert!(f.sphere_visible([0.0, 0.0, -5.0], 1.0));
    assert!(!f.sphere_visible([50.0, 0.0, -5.0], 1.0));
}

#[test]
fn cull_frustum_only_compacts_in_order() {
    let scene = vec![
        inst([-0.5, -0.5, -6.0], [0.5, 0.5, -5.0], 0, 10), // visible
        inst([50.0, -0.5, -6.0], [60.0, 0.5, -5.0], 0, 11), // frustum
        inst([-1.0, -1.0, -11.0], [1.0, 1.0, -10.0], 0, 12), // visible
        inst([-0.5, -0.5, -6.0], [0.5, 0.5, -5.0], FLAG_DISABLED, 13),
        inst([500.0, 0.0, -6.0], [510.0, 1.0, -5.0], FLAG_NO_CULL, 14),
    ];
    let out = cull_instances(&scene, &params(CullMode::FrustumOnly), None);
    assert_eq!(out.visible_ids, vec![10, 12, 14]);
    assert_eq!(out.stats.visible, 3);
    assert_eq!(out.stats.frustum_culled, 1);
    assert_eq!(out.stats.disabled, 1);
    assert_eq!(out.stats.hiz_culled, 0);
    // Commands carry the slot as first_instance, draw fields verbatim.
    assert_eq!(out.commands.len(), 3);
    assert_eq!(out.commands[0].first_instance, 0);
    assert_eq!(out.commands[1].first_instance, 1);
    assert_eq!(out.commands[1].first_index, 12 * 36);
    assert_eq!(out.commands[2].index_count, 36);
    assert_eq!(out.commands[2].instance_count, 1);
}

#[test]
fn cull_hiz_occludes_behind_wall() {
    // Wall at depth 0.5 over the whole 64x64 buffer.
    let pyr = DepthPyramid::build(&vec![0.5f32; 64 * 64], 64, 64).unwrap();
    // Near box (z=-2, depth ~0.95 with near 0.1? no: depth grows
    // with distance; z=-2 is much nearer than the wall plane the
    // pyramid encodes only if its NDC depth < 0.5).
    // near=0.1 far=100: NDC z at 2m ~= 0.95, at 0.19m ~= 0.5.
    // Use a nearer camera setup instead: near 1, far 11 puts
    // z=-2 at depth 0.55 and z=-6 at 0.916.
    let vp2 = Mat4::perspective_vulkan(std::f32::consts::FRAC_PI_2, 1.0, 1.0, 11.0).unwrap();
    let mut p = CullParams::new(vp2, (64, 64), CullBudget::DESKTOP);
    p.mode = CullMode::FrustumAndHiz;
    let scene = vec![
        // depth ~0.55 > wall 0.5: occluded.
        inst([-0.2, -0.2, -2.2], [0.2, 0.2, -2.0], 0, 1),
        // Same box, occlusion-exempt: visible.
        inst([-0.2, -0.2, -2.2], [0.2, 0.2, -2.0], FLAG_NO_OCCLUSION, 2),
        // Very near box, depth < 0.5: visible.
        inst([-0.05, -0.05, -1.15], [0.05, 0.05, -1.05], 0, 3),
    ];
    let out = cull_instances(&scene, &p, Some(&pyr));
    assert_eq!(out.visible_ids, vec![2, 3]);
    assert_eq!(out.stats.hiz_culled, 1);
    // FrustumOnly ignores the pyramid entirely.
    p.mode = CullMode::FrustumOnly;
    let out = cull_instances(&scene, &p, Some(&pyr));
    assert_eq!(out.visible_ids, vec![1, 2, 3]);
    // No pyramid: occlusion cannot cull.
    p.mode = CullMode::FrustumAndHiz;
    let out = cull_instances(&scene, &p, None);
    assert_eq!(out.visible_ids, vec![1, 2, 3]);
    // Bias larger than the depth gap keeps the occluded box.
    p.bias = 0.5;
    let out = cull_instances(&scene, &p, Some(&pyr));
    assert_eq!(out.visible_ids, vec![1, 2, 3]);
}

#[test]
fn cull_mode_off_and_tier_cap() {
    let scene: Vec<GpuInstance> = (0..10)
        .map(|i| inst([50.0, 0.0, -6.0], [60.0, 1.0, -5.0], 0, i))
        .collect();
    let out = cull_instances(&scene, &params(CullMode::Off), None);
    assert_eq!(out.stats.visible, 10);
    // Tier cap: only the first max_instances are tested/drawn,
    // the rest are loud overflow, never silently drawn.
    let mut p = params(CullMode::Off);
    p.max_instances = 4;
    let out = cull_instances(&scene, &p, None);
    assert_eq!(out.stats.visible, 4);
    assert_eq!(out.stats.overflow, 6);
    assert_eq!(out.visible_ids, vec![0, 1, 2, 3]);
}

#[test]
fn budgets_match_harness_tiers() {
    assert_eq!(CullBudget::for_tier_name("mobile"), CullBudget::MOBILE);
    assert_eq!(CullBudget::for_tier_name("balanced"), CullBudget::BALANCED);
    assert_eq!(CullBudget::for_tier_name("all-on"), CullBudget::DESKTOP);
    assert_eq!(CullBudget::MOBILE.max_hiz_levels, 4);
    assert_eq!(CullBudget::BALANCED.max_hiz_levels, 6);
    const {
        assert!(CullBudget::MOBILE.max_instances < CullBudget::BALANCED.max_instances);
        assert!(CullBudget::BALANCED.max_instances < CullBudget::DESKTOP.max_instances);
    }
    assert_eq!(CullBudget::workgroups(0), 1);
    assert_eq!(CullBudget::workgroups(256), 1);
    assert_eq!(CullBudget::workgroups(257), 2);
}

#[test]
fn gpu_instance_pack_roundtrip_and_layout() {
    let a = inst([-1.0, -2.0, -3.0], [4.0, 5.0, 6.0], FLAG_NO_CULL, 42);
    assert_eq!(GpuInstance::BYTES, 64);
    assert_eq!(std::mem::size_of::<GpuInstance>(), 64);
    let bytes = pack_instances(&[a, a]);
    assert_eq!(bytes.len(), 128);
    assert_eq!(GpuInstance::unpack(&bytes[..64]), Some(a));
    assert_eq!(GpuInstance::unpack(&bytes[..32]), None);
    // Flags live at word 7, ids at words 12..16 (std430 contract).
    let word = |i: usize| u32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
    assert_eq!(word(7), FLAG_NO_CULL);
    assert_eq!(word(12), 42);
    assert_eq!(word(8), 36);
    // Inverted AABB axes are normalised, radius is half-diagonal.
    let inv = inst([4.0, 5.0, 6.0], [-1.0, -2.0, -3.0], 0, 1);
    assert_eq!(inv.aabb_min, [-1.0, -2.0, -3.0]);
    assert!(inv.sphere_radius > 5.0);
}

#[test]
fn params_pack_layout() {
    let p = params(CullMode::FrustumAndHiz);
    let packed = p.pack(1234);
    assert_eq!(packed.len(), CullParams::PACKED_BYTES);
    let word = |off: usize| u32::from_le_bytes(packed[off..off + 4].try_into().unwrap());
    let float = |off: usize| f32::from_le_bytes(packed[off..off + 4].try_into().unwrap());
    assert_eq!(word(160), 1234); // instance_count
    assert_eq!(word(164), 2); // mode
    assert_eq!(float(176), 64.0); // viewport w
    assert_eq!(float(180), 64.0); // viewport h
                                  // Near plane normal points down -Z (inside is -Z of camera).
    assert!(float(64 + 4 * 16 + 2 * 4) < -0.99);
}

#[test]
fn upload_ranges_coalesce() {
    // Sorted/deduped, gap merge, out-of-range ignored.
    assert_eq!(upload_ranges(&[], 100, 4), Vec::new());
    assert_eq!(
        upload_ranges(&[5, 3, 4, 3, 999], 100, 0),
        vec![(3 * 64, 3 * 64)]
    );
    assert_eq!(
        upload_ranges(&[0, 10], 100, 4),
        vec![(0, 64), (10 * 64, 64)]
    );
    // Gap of 4 unchanged records merges 0 and 5 into one range.
    assert_eq!(upload_ranges(&[0, 5], 100, 4), vec![(0, 6 * 64)]);
    assert_eq!(upload_ranges(&[0, 6], 100, 4), vec![(0, 64), (6 * 64, 64)]);
}
