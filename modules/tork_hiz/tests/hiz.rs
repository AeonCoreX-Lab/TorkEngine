use tork_hiz::{
    compact_indirect, compact_into, is_occluded, mip_count, project_aabb, visible_indices, Aabb,
    DepthPyramid, DrawIndexedIndirect, Mat4, Projection, PyramidError, ScreenRect, Vec3, VisId,
    BACKGROUND_32, BACKGROUND_64,
};

fn rect(min_x: f32, min_y: f32, max_x: f32, max_y: f32, nearest: f32) -> ScreenRect {
    ScreenRect {
        min_x,
        min_y,
        max_x,
        max_y,
        nearest_depth: nearest,
        farthest_depth: nearest,
    }
}

// ---- pyramid ----

#[test]
fn mip_count_values() {
    assert_eq!(mip_count(0, 64), 0);
    assert_eq!(mip_count(1, 1), 1);
    assert_eq!(mip_count(64, 64), 7);
    assert_eq!(mip_count(1920, 1080), 11);
    assert_eq!(mip_count(3, 5), 3);
}

#[test]
fn pyramid_build_rejects_bad_input() {
    assert_eq!(
        DepthPyramid::build(&[], 0, 4).unwrap_err(),
        PyramidError::EmptyDimensions
    );
    assert_eq!(
        DepthPyramid::build(&[0.5; 3], 2, 2).unwrap_err(),
        PyramidError::SizeMismatch {
            expected: 4,
            actual: 3
        }
    );
}

#[test]
fn pyramid_max_reduction() {
    // 4x4 with one far texel per quadrant at distinct depths.
    let mut depth = vec![0.1f32; 16];
    depth[0] = 0.9; // top-left quadrant
    depth[1 * 4 + 3] = 0.7; // top-right
    depth[3 * 4 + 1] = 0.6; // bottom-left
    depth[3 * 4 + 3] = 0.8; // bottom-right
    let pyr = DepthPyramid::build(&depth, 4, 4).unwrap();
    assert_eq!(pyr.level_count(), 3);
    assert_eq!(pyr.base_size(), (4, 4));
    assert_eq!(pyr.sample_max(1, 0, 0), 0.9);
    assert_eq!(pyr.sample_max(1, 1, 0), 0.7);
    assert_eq!(pyr.sample_max(1, 0, 1), 0.6);
    assert_eq!(pyr.sample_max(1, 1, 1), 0.8);
    assert_eq!(pyr.sample_max(2, 0, 0), 0.9);
    // Mip index clamps to the coarsest level.
    assert_eq!(pyr.sample_max(99, 0, 0), 0.9);
}

#[test]
fn pyramid_odd_dimensions() {
    let depth: Vec<f32> = (0..15).map(|i| i as f32 / 100.0).collect(); // 5x3
    let pyr = DepthPyramid::build(&depth, 5, 3).unwrap();
    assert_eq!(pyr.level(1).width, 3);
    assert_eq!(pyr.level(1).height, 2);
    assert_eq!(pyr.level(2).width, 2);
    assert_eq!(pyr.level(2).height, 1);
    assert_eq!(pyr.level_count(), 4);
    // Global max survives to the 1x1 level.
    assert!((pyr.sample_max(3, 0, 0) - 0.14).abs() < 1e-6);
}

#[test]
fn pyramid_sanitises_non_finite_and_clamps() {
    let depth = vec![f32::NAN, f32::INFINITY, -0.5, 2.0];
    let pyr = DepthPyramid::build(&depth, 2, 2).unwrap();
    assert_eq!(pyr.sample_max(0, 0, 0), 1.0); // NaN -> far, never occludes
    assert_eq!(pyr.sample_max(0, 1, 0), 1.0);
    assert_eq!(pyr.sample_max(0, 0, 1), 0.0);
    assert_eq!(pyr.sample_max(0, 1, 1), 1.0);
}

#[test]
fn mip_for_footprint_selection() {
    let pyr = DepthPyramid::build(&vec![0.5; 256 * 256], 256, 256).unwrap();
    assert_eq!(pyr.mip_for_footprint(0.5), 0);
    assert_eq!(pyr.mip_for_footprint(1.0), 0);
    assert_eq!(pyr.mip_for_footprint(2.0), 1);
    assert_eq!(pyr.mip_for_footprint(15.0), 3);
    assert_eq!(pyr.mip_for_footprint(16.0), 4);
    assert_eq!(pyr.mip_for_footprint(100_000.0), 8); // clamped to last level
    assert_eq!(pyr.mip_for_footprint(f32::NAN), 0);
}

#[test]
fn footprint_max_scans_touched_texels() {
    // 8x8, near everywhere except one far texel at (5, 5).
    let mut depth = vec![0.2f32; 64];
    depth[5 * 8 + 5] = 0.95;
    let pyr = DepthPyramid::build(&depth, 8, 8).unwrap();
    // Rectangle covering the far texel sees it.
    let m = pyr.footprint_max((0.5, 0.5), (0.75, 0.75), 0);
    assert_eq!(m, 0.95);
    // Rectangle away from it does not.
    let m = pyr.footprint_max((0.0, 0.0), (0.25, 0.25), 0);
    assert_eq!(m, 0.2);
    // Reversed corners are normalised.
    let m = pyr.footprint_max((0.75, 0.75), (0.5, 0.5), 0);
    assert_eq!(m, 0.95);
}

// ---- projection ----

fn camera() -> Mat4 {
    Mat4::perspective_vulkan(60f32.to_radians(), 16.0 / 9.0, 0.1, 100.0).unwrap()
}

#[test]
fn perspective_rejects_degenerate_params() {
    assert!(Mat4::perspective_vulkan(0.0, 1.0, 0.1, 100.0).is_none());
    assert!(Mat4::perspective_vulkan(1.0, 0.0, 0.1, 100.0).is_none());
    assert!(Mat4::perspective_vulkan(1.0, 1.0, 0.0, 100.0).is_none());
    assert!(Mat4::perspective_vulkan(1.0, 1.0, 10.0, 5.0).is_none());
    assert!(Mat4::perspective_vulkan(f32::NAN, 1.0, 0.1, 100.0).is_none());
}

#[test]
fn project_centered_box() {
    let aabb = Aabb::new(Vec3::new(-1.0, -1.0, -11.0), Vec3::new(1.0, 1.0, -9.0));
    match project_aabb(&aabb, &camera(), (1920, 1080)) {
        Projection::Rect(r) => {
            assert!((r.min_x + r.max_x - 1920.0).abs() < 1.0, "centred horizontally: {r:?}");
            assert!((r.min_y + r.max_y - 1080.0).abs() < 1.0, "centred vertically: {r:?}");
            assert!(r.nearest_depth > 0.0 && r.nearest_depth < r.farthest_depth);
            assert!(r.farthest_depth < 1.0);
        }
        other => panic!("expected Rect, got {other:?}"),
    }
}

#[test]
fn project_offset_box_lands_in_correct_quadrant() {
    // Right and up in view space => right and top on screen.
    let aabb = Aabb::new(Vec3::new(2.0, 2.0, -11.0), Vec3::new(3.0, 3.0, -10.0));
    match project_aabb(&aabb, &camera(), (1920, 1080)) {
        Projection::Rect(r) => {
            assert!(r.min_x > 960.0, "right half: {r:?}");
            assert!(r.max_y < 540.0, "top half: {r:?}");
        }
        other => panic!("expected Rect, got {other:?}"),
    }
}

#[test]
fn project_behind_camera_never_culls() {
    let aabb = Aabb::new(Vec3::new(-1.0, -1.0, 5.0), Vec3::new(1.0, 1.0, 10.0));
    assert_eq!(
        project_aabb(&aabb, &camera(), (1920, 1080)),
        Projection::BehindCamera
    );
    // Straddling the camera plane is also BehindCamera.
    let aabb = Aabb::new(Vec3::new(-1.0, -1.0, -5.0), Vec3::new(1.0, 1.0, 5.0));
    assert_eq!(
        project_aabb(&aabb, &camera(), (1920, 1080)),
        Projection::BehindCamera
    );
    // Non-finite input is conservative too.
    let aabb = Aabb::new(Vec3::new(f32::NAN, 0.0, -5.0), Vec3::new(1.0, 1.0, -4.0));
    assert_eq!(
        project_aabb(&aabb, &camera(), (1920, 1080)),
        Projection::BehindCamera
    );
}

#[test]
fn project_off_screen() {
    let aabb = Aabb::new(Vec3::new(100.0, -1.0, -11.0), Vec3::new(101.0, 1.0, -10.0));
    assert_eq!(
        project_aabb(&aabb, &camera(), (1920, 1080)),
        Projection::OffScreen
    );
}

#[test]
fn project_partially_off_screen_clamps() {
    // Big box covering more than the screen.
    let aabb = Aabb::new(Vec3::new(-50.0, -50.0, -11.0), Vec3::new(50.0, 50.0, -10.0));
    match project_aabb(&aabb, &camera(), (800, 600)) {
        Projection::Rect(r) => {
            assert_eq!(r.min_x, 0.0);
            assert_eq!(r.min_y, 0.0);
            assert_eq!(r.max_x, 800.0);
            assert_eq!(r.max_y, 600.0);
        }
        other => panic!("expected Rect, got {other:?}"),
    }
}

// ---- occlusion ----

#[test]
fn occlusion_wall() {
    let pyr = DepthPyramid::build(&vec![0.5; 64 * 64], 64, 64).unwrap();
    assert!(is_occluded(&pyr, &rect(8.0, 8.0, 56.0, 56.0, 0.8), 0.0));
    assert!(!is_occluded(&pyr, &rect(8.0, 8.0, 56.0, 56.0, 0.2), 0.0));
    // Exactly at the wall depth: not occluded (strictly farther required).
    assert!(!is_occluded(&pyr, &rect(8.0, 8.0, 56.0, 56.0, 0.5), 0.0));
    // Bias protects against acne: 0.51 vs wall 0.5 with bias 0.02 is visible.
    assert!(!is_occluded(&pyr, &rect(8.0, 8.0, 56.0, 56.0, 0.51), 0.02));
    assert!(is_occluded(&pyr, &rect(8.0, 8.0, 56.0, 56.0, 0.51), 0.0));
}

#[test]
fn occlusion_hole_in_wall() {
    // Wall at 0.5 with a far hole (background 1.0) in the middle:
    // an object behind the wall but visible through the hole must
    // not be culled when its rect covers the hole.
    let mut depth = vec![0.5f32; 64 * 64];
    for y in 28..36 {
        for x in 28..36 {
            depth[y * 64 + x] = 1.0;
        }
    }
    let pyr = DepthPyramid::build(&depth, 64, 64).unwrap();
    // Rect over the hole: visible.
    assert!(!is_occluded(&pyr, &rect(24.0, 24.0, 40.0, 40.0, 0.8), 0.0));
    // Rect fully behind solid wall: occluded.
    assert!(is_occluded(&pyr, &rect(2.0, 2.0, 14.0, 14.0, 0.8), 0.0));
}

#[test]
fn occlusion_conservative_cases() {
    let pyr = DepthPyramid::build(&vec![0.1; 64 * 64], 64, 64).unwrap();
    // Empty rect: never occluded.
    assert!(!is_occluded(&pyr, &rect(10.0, 10.0, 10.0, 20.0, 0.9), 0.0));
    // NaN nearest depth: never occluded.
    assert!(!is_occluded(&pyr, &rect(10.0, 10.0, 20.0, 20.0, f32::NAN), 0.0));
    // Negative bias is treated as zero, not as extra culling.
    assert!(is_occluded(&pyr, &rect(10.0, 10.0, 20.0, 20.0, 0.105), -1.0));
}

// ---- visibility buffer ----

#[test]
fn vis_id_64_round_trip() {
    for (inst, tri) in [(0, 0), (1, 2), (123_456, 789_012), (u32::MAX - 1, u32::MAX)] {
        let id = VisId::new(inst, tri);
        assert_eq!(VisId::unpack64(id.pack64()), id);
        assert!(!VisId::is_background64(id.pack64()));
    }
    assert!(VisId::is_background64(BACKGROUND_64));
    assert_eq!(VisId::unpack64(BACKGROUND_64), VisId::new(u32::MAX, u32::MAX));
}

#[test]
fn vis_id_32_round_trip_and_limits() {
    let id = VisId::new(VisId::max_instance32(), VisId::max_triangle32() - 1);
    let packed = id.pack32().unwrap();
    assert_eq!(VisId::unpack32(packed), id);
    assert!(!VisId::is_background32(packed));
    assert!(VisId::is_background32(BACKGROUND_32));
    // Max instance + max triangle would collide with background.
    assert_eq!(
        VisId::new(VisId::max_instance32(), VisId::max_triangle32()).pack32(),
        None
    );
    // Out-of-range fields are rejected, not truncated.
    assert_eq!(VisId::new(VisId::max_instance32() + 1, 0).pack32(), None);
    assert_eq!(VisId::new(0, VisId::max_triangle32() + 1).pack32(), None);
    assert_eq!(VisId::new(0, 0).pack32(), Some(0));
}

// ---- indirect compaction ----

fn cmd(i: u32) -> DrawIndexedIndirect {
    DrawIndexedIndirect::new(36, 1, i * 36, 0, i)
}

#[test]
fn compact_preserves_order_and_drops_hidden() {
    let cmds: Vec<_> = (0..5).map(cmd).collect();
    let visible = [true, false, true, false, true];
    let out = compact_indirect(&cmds, &visible);
    assert_eq!(out, vec![cmd(0), cmd(2), cmd(4)]);
    assert_eq!(visible_indices(&visible), vec![0, 2, 4]);
}

#[test]
fn compact_edge_cases() {
    let cmds: Vec<_> = (0..3).map(cmd).collect();
    // All hidden / all visible / empty.
    assert!(compact_indirect(&cmds, &[false; 3]).is_empty());
    assert_eq!(compact_indirect(&cmds, &[true; 3]).len(), 3);
    assert!(compact_indirect(&[], &[]).is_empty());
    // Mismatched lengths: shorter wins, unflagged commands dropped.
    assert_eq!(compact_indirect(&cmds, &[true]).len(), 1);
    assert_eq!(compact_indirect(&cmds[..1], &[true, true, true]).len(), 1);
}

#[test]
fn compact_into_fixed_buffer() {
    let cmds: Vec<_> = (0..5).map(cmd).collect();
    let visible = [true, true, false, true, true];
    let mut out = [DrawIndexedIndirect::EMPTY; 3];
    // Capacity 3 < 4 visible: writes 3, reports 3.
    assert_eq!(compact_into(&cmds, &visible, &mut out), 3);
    assert_eq!(out, [cmd(0), cmd(1), cmd(3)]);
    // Zero capacity writes nothing.
    let mut none: [DrawIndexedIndirect; 0] = [];
    assert_eq!(compact_into(&cmds, &visible, &mut none), 0);
}

#[test]
fn draw_command_layout_matches_vulkan() {
    // VkDrawIndexedIndirectCommand: five 32-bit fields, 20 bytes.
    assert_eq!(std::mem::size_of::<DrawIndexedIndirect>(), 20);
    assert!(DrawIndexedIndirect::EMPTY.is_empty());
    assert!(!cmd(0).is_empty());
}
