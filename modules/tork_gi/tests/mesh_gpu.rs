//! Mesh voxelisation + GPU layout contract tests: BVH exactness
//! against brute force, pseudo-normal sign, conservative surface
//! marking, voxelised-mesh GI through the cascade solver, packed
//! atlas parity with the CPU grid, and GPU plan structure parity
//! with the CPU solver.

use tork_gi::gpu_layout::{GI_WORKGROUP, LEVEL_CONFIG_VEC4S, TRIANGLE_VEC4S, VOXEL_VEC4S};
use tork_gi::{
    atlas_shell, candidate_bricks, closest_point_triangle, pack_brick_grid, pack_triangles,
    triangle_box_overlap, voxelise_mesh, Cascade3Settings, DistanceMode, GiSolver3D,
    GpuCascadePlan, GpuPlanError, MergeMode, RadianceCascades3D, Scene3D, TemporalSettings,
    Triangle, TriangleMesh, Vec3, VoxeliseSettings,
};

fn room_mesh() -> TriangleMesh {
    // Closed room shell seen from inside would need inward winding;
    // instead build solid blocks: red floor slab + emissive block,
    // the mesh analogue of the solver bench scene.
    let mut triangles = Vec::new();
    for mesh in [
        TriangleMesh::box_mesh(
            Vec3::new(-4.0, -2.0, -4.0),
            Vec3::new(4.0, -1.0, 4.0),
            Vec3::new(0.8, 0.25, 0.2),
            Vec3::ZERO,
        ),
        TriangleMesh::box_mesh(
            Vec3::new(1.5, 1.0, -0.5),
            Vec3::new(2.5, 2.0, 0.5),
            Vec3::ZERO,
            Vec3::splat(4.0),
        ),
    ] {
        triangles.extend_from_slice(mesh.triangles());
    }
    TriangleMesh::new(triangles).unwrap()
}

#[test]
fn mesh_validation_rejects_bad_input() {
    assert!(TriangleMesh::new(vec![]).is_err());
    let degenerate = Triangle::new(
        [
            Vec3::ZERO,
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(2.0, 0.0, 0.0),
        ],
        Vec3::ONE,
        Vec3::ZERO,
    );
    assert!(TriangleMesh::new(vec![degenerate]).is_err());
    let nan = Triangle::new(
        [
            Vec3::ZERO,
            Vec3::new(f32::NAN, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
        ],
        Vec3::ONE,
        Vec3::ZERO,
    );
    assert!(TriangleMesh::new(vec![nan]).is_err());
    assert!(TriangleMesh::from_indexed(&[Vec3::ZERO], &[0, 1, 2], Vec3::ONE, Vec3::ZERO).is_err());
    assert!(TriangleMesh::from_indexed(
        &[
            Vec3::ZERO,
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0)
        ],
        &[0, 1],
        Vec3::ONE,
        Vec3::ZERO
    )
    .is_err());
}

#[test]
fn signed_distance_inside_outside_and_material() {
    let mesh = TriangleMesh::box_mesh(
        Vec3::splat(-1.0),
        Vec3::splat(1.0),
        Vec3::new(0.2, 0.4, 0.6),
        Vec3::ZERO,
    );
    let (outside, _) = mesh.signed_distance(Vec3::new(3.0, 0.0, 0.0));
    assert!((outside - 2.0).abs() < 1e-5, "outside {outside}");
    let (inside, _) = mesh.signed_distance(Vec3::ZERO);
    assert!((inside + 1.0).abs() < 1e-5, "inside {inside}");
    // Corner region: pseudo-normal sign must still say outside.
    let (corner, _) = mesh.signed_distance(Vec3::new(2.0, 2.0, 2.0));
    assert!((corner - 3.0f32.sqrt()).abs() < 1e-5, "corner {corner}");
    // Edge region.
    let (edge, _) = mesh.signed_distance(Vec3::new(2.0, 2.0, 0.0));
    assert!((edge - 2.0f32.sqrt()).abs() < 1e-5, "edge {edge}");
    // Just inside a face.
    let (shallow, tri) = mesh.signed_distance(Vec3::new(0.9, 0.0, 0.0));
    assert!((shallow + 0.1).abs() < 1e-5);
    assert_eq!(mesh.triangles()[tri].albedo, Vec3::new(0.2, 0.4, 0.6));
    // Unsigned never goes negative.
    let (unsigned, _) = mesh.unsigned_distance(Vec3::ZERO);
    assert!((unsigned - 1.0).abs() < 1e-5);
}

#[test]
fn bvh_closest_matches_brute_force() {
    // Deterministic pseudo-random soup of small boxes.
    let mut triangles = Vec::new();
    let mut state = 0x1234_5678u32;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        (state % 10_000) as f32 / 10_000.0
    };
    for _ in 0..60 {
        let center = Vec3::new(
            next() * 10.0 - 5.0,
            next() * 10.0 - 5.0,
            next() * 10.0 - 5.0,
        );
        let half = 0.2 + next() * 0.8;
        let box_mesh = TriangleMesh::box_mesh(
            center - Vec3::splat(half),
            center + Vec3::splat(half),
            Vec3::ONE,
            Vec3::ZERO,
        );
        triangles.extend_from_slice(box_mesh.triangles());
    }
    let mesh = TriangleMesh::new(triangles).unwrap();
    assert!(mesh.bvh_nodes() > 1);
    for i in 0..200 {
        let p = Vec3::new(
            (i as f32 * 0.37) % 12.0 - 6.0,
            (i as f32 * 0.91) % 12.0 - 6.0,
            (i as f32 * 0.53) % 12.0 - 6.0,
        );
        let hit = mesh.closest(p);
        let mut brute = f32::INFINITY;
        for tri in mesh.triangles() {
            let (point, _) = closest_point_triangle(p, tri);
            brute = brute.min((p - point).length());
        }
        assert!(
            (hit.distance - brute).abs() < 1e-5,
            "p {p:?} bvh {} brute {brute}",
            hit.distance
        );
    }
}

#[test]
fn triangle_box_overlap_is_conservative() {
    let tri = Triangle::new(
        [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(2.0, 0.0, 0.0),
            Vec3::new(0.0, 2.0, 0.0),
        ],
        Vec3::ONE,
        Vec3::ZERO,
    );
    // Box the triangle plane passes through.
    assert!(triangle_box_overlap(
        &tri,
        Vec3::new(0.4, 0.4, -0.1),
        Vec3::new(0.6, 0.6, 0.1)
    ));
    // Box above the plane.
    assert!(!triangle_box_overlap(
        &tri,
        Vec3::new(0.4, 0.4, 0.5),
        Vec3::new(0.6, 0.6, 0.7)
    ));
    // Box in the plane but past the hypotenuse (x+y>2): SAT must
    // reject where a plain AABB test would accept.
    assert!(!triangle_box_overlap(
        &tri,
        Vec3::new(1.6, 1.6, -0.1),
        Vec3::new(1.9, 1.9, 0.1)
    ));
}

#[test]
fn voxelised_mesh_bakes_sdf_material_and_stats() {
    let mesh = room_mesh();
    let settings = VoxeliseSettings {
        origin: Vec3::new(-4.0, -2.0, -4.0),
        voxel_size: 0.125,
        brick_dims: [8, 4, 8],
        narrow_band: 0.0,
        mode: DistanceMode::Signed,
    };
    let baked = voxelise_mesh(&mesh, settings);
    assert_eq!(baked.stats.triangles, 24);
    assert!(baked.stats.allocated_bricks > 0);
    assert!(baked.stats.allocated_bricks < baked.stats.total_bricks);
    assert!(baked.stats.surface_voxels > 0);
    // Inside the floor slab: negative. Above it: positive.
    assert!(baked.grid.sample_sdf(Vec3::new(0.0, -1.5, 0.0)) < 0.0);
    assert!(baked.grid.sample_sdf(Vec3::new(0.0, 0.0, 0.0)) > 0.0);
    // Material near the emissive block carries emission; floor
    // carries red albedo.
    let (_, emissive) = baked.grid.sample_material(Vec3::new(2.0, 1.5, 0.0));
    assert!(emissive.x > 1.0, "emissive {emissive:?}");
    let (albedo, _) = baked.grid.sample_material(Vec3::new(0.0, -1.5, 0.0));
    assert!(albedo.x > albedo.y && albedo.x > 0.4, "albedo {albedo:?}");
    // Determinism.
    let again = voxelise_mesh(&mesh, settings);
    assert_eq!(baked.stats, again.stats);
    assert_eq!(
        pack_brick_grid(&baked.grid).voxels,
        pack_brick_grid(&again.grid).voxels
    );
}

#[test]
fn voxelised_mesh_feeds_cascade_solver() {
    let mesh = room_mesh();
    let baked = voxelise_mesh(
        &mesh,
        VoxeliseSettings {
            origin: Vec3::new(-4.0, -2.0, -4.0),
            voxel_size: 0.125,
            brick_dims: [8, 4, 8],
            narrow_band: 0.0,
            mode: DistanceMode::Signed,
        },
    );
    let settings = Cascade3Settings {
        bounds_min: Vec3::new(-4.0, -2.0, -4.0),
        bounds_max: Vec3::new(4.0, 2.0, 4.0),
        levels: 4,
        base_spacing: 0.5,
        base_octa_res: 4,
        base_interval: 0.5,
        background: Vec3::splat(0.02),
        merge_mode: MergeMode::TrilinearFix,
        ..Cascade3Settings::default()
    };
    // No hysteresis: bounce feedback still iterates, but the test
    // converges in a few builds instead of paying the temporal
    // lag in debug CI (convergence itself is covered in gi3.rs).
    let temporal = TemporalSettings {
        hysteresis: 0.0,
        change_scale: 0.0,
    };
    let mut solver = GiSolver3D::new(settings, temporal);
    let report = solver.solve(&baked.grid, 1e-3, 40);
    assert!(report.iterations > 1);
    // Down-facing irradiance at room centre is red-tinted by the
    // floor bounce (same signature as the analytic bench scene).
    let down = solver.sample_irradiance(Vec3::ZERO, Vec3::new(0.0, -1.0, 0.0));
    assert!(down.x > down.y && down.x > 0.01, "down {down:?}");
    // Up-facing sees the emissive block's side of the room.
    let up = solver.sample_irradiance(Vec3::new(2.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0));
    assert!(up.x > 0.05, "up {up:?}");
}

#[test]
fn unsigned_shell_voxelisation() {
    // Single open quad (two triangles), no inside.
    let quad = TriangleMesh::new(vec![
        Triangle::new(
            [
                Vec3::new(-2.0, 0.0, -2.0),
                Vec3::new(-2.0, 0.0, 2.0),
                Vec3::new(2.0, 0.0, 2.0),
            ],
            Vec3::splat(0.5),
            Vec3::ZERO,
        ),
        Triangle::new(
            [
                Vec3::new(-2.0, 0.0, -2.0),
                Vec3::new(2.0, 0.0, 2.0),
                Vec3::new(2.0, 0.0, -2.0),
            ],
            Vec3::splat(0.5),
            Vec3::ZERO,
        ),
    ])
    .unwrap();
    let baked = voxelise_mesh(
        &quad,
        VoxeliseSettings {
            origin: Vec3::new(-2.0, -1.0, -2.0),
            voxel_size: 0.125,
            brick_dims: [4, 2, 4],
            narrow_band: 0.0,
            mode: DistanceMode::Unsigned,
        },
    );
    assert!(baked.stats.surface_voxels > 0);
    // Near the shell distance is small on both sides, never negative.
    let above = baked.grid.sample_sdf(Vec3::new(0.0, 0.1, 0.0));
    let below = baked.grid.sample_sdf(Vec3::new(0.0, -0.1, 0.0));
    assert!((0.0..0.3).contains(&above), "above {above}");
    assert!((0.0..0.3).contains(&below), "below {below}");
}

#[test]
fn packed_atlas_matches_cpu_grid_sampling() {
    let mesh = room_mesh();
    let baked = voxelise_mesh(&mesh, VoxeliseSettings::fit(&mesh, 0.25, 4));
    let atlas = pack_brick_grid(&baked.grid);
    assert_eq!(atlas.allocated_bricks(), baked.grid.allocated_bricks());
    assert_eq!(
        atlas.voxels.len(),
        atlas.allocated_bricks() * 512 * VOXEL_VEC4S
    );
    assert_eq!(atlas.index_bytes().len(), atlas.brick_index.len() * 4);
    for i in 0..64 {
        let p = Vec3::new(
            -3.5 + (i % 8) as f32 * 0.9,
            -1.8 + ((i / 8) % 4) as f32 * 0.9,
            -3.0 + (i / 32) as f32 * 2.7,
        );
        let (sdf, albedo, emissive) = atlas.sample(p);
        let cpu_sdf = baked.grid.sample_sdf(p);
        let (cpu_albedo, cpu_emissive) = baked.grid.sample_material(p);
        assert!(
            (sdf - cpu_sdf).abs() < 1e-6,
            "sdf {sdf} vs {cpu_sdf} at {p:?}"
        );
        assert!((albedo - cpu_albedo).length() < 1e-6);
        assert!((emissive - cpu_emissive).length() < 1e-6);
    }
}

#[test]
fn pack_triangles_layout() {
    let mesh = room_mesh();
    let packed = pack_triangles(&mesh);
    assert_eq!(packed.len(), mesh.triangle_count() * TRIANGLE_VEC4S);
    let tri = &mesh.triangles()[0];
    assert_eq!(packed[0][0], tri.positions[0].x);
    assert_eq!(packed[0][3], tri.albedo.x);
    assert_eq!(packed[1][3], tri.albedo.y);
    assert_eq!(packed[2][3], tri.albedo.z);
    assert_eq!(packed[3][0], tri.emissive.x);
    // Corner pseudo-normals are unit length.
    for record in &packed[4..7] {
        let len = (record[0] * record[0] + record[1] * record[1] + record[2] * record[2]).sqrt();
        assert!((len - 1.0).abs() < 1e-5);
    }
}

#[test]
fn candidate_bricks_cover_allocated_bricks() {
    let mesh = room_mesh();
    let settings = VoxeliseSettings {
        origin: Vec3::new(-4.0, -2.0, -4.0),
        voxel_size: 0.125,
        brick_dims: [8, 4, 8],
        narrow_band: 0.0,
        mode: DistanceMode::Signed,
    };
    let baked = voxelise_mesh(&mesh, settings);
    let candidates = candidate_bricks(
        &mesh,
        settings.origin,
        settings.voxel_size,
        settings.brick_dims,
        settings.narrow_band,
    );
    // Every brick the exact bake allocated must be a candidate:
    // the GPU dispatch would otherwise miss geometry.
    for (coord, _) in baked.grid.bricks() {
        assert!(candidates.contains(&coord), "missing candidate {coord:?}");
    }
    let shell = atlas_shell(
        settings.origin,
        settings.voxel_size,
        settings.brick_dims,
        baked.grid.narrow_band(),
        &candidates,
    );
    assert_eq!(shell.allocated_bricks(), candidates.len());
}

#[test]
fn gpu_plan_structure_matches_cpu_solver() {
    let mesh = room_mesh();
    let baked = voxelise_mesh(&mesh, VoxeliseSettings::fit(&mesh, 0.25, 4));
    let atlas = pack_brick_grid(&baked.grid);
    let settings = Cascade3Settings {
        bounds_min: Vec3::new(-4.0, -2.0, -4.0),
        bounds_max: Vec3::new(4.0, 2.0, 4.0),
        levels: 4,
        base_spacing: 0.5,
        base_octa_res: 4,
        base_interval: 0.5,
        background: Vec3::splat(0.02),
        merge_mode: MergeMode::TrilinearFix,
        ..Cascade3Settings::default()
    };
    let plan = GpuCascadePlan::new(settings, &atlas, 0.9, 1.0).unwrap();
    let cpu = RadianceCascades3D::build(&Scene3D::new(Vec3::ZERO), settings, None);
    assert_eq!(plan.levels.len(), cpu.levels().len());
    for (gpu_level, cpu_level) in plan.levels.iter().zip(cpu.levels()) {
        assert_eq!(gpu_level.dims, cpu_level.dims);
        assert_eq!(gpu_level.octa_res, cpu_level.octa_res);
        assert_eq!(gpu_level.interval, cpu_level.interval);
        assert_eq!(gpu_level.probe_count(), cpu_level.probe_count());
        assert_eq!(gpu_level.ray_count(), cpu_level.ray_count());
        assert_eq!(
            gpu_level.cascade_groups(),
            (gpu_level.ray_count() as u32).div_ceil(GI_WORKGROUP)
        );
    }
    assert_eq!(plan.total_rays(), cpu.total_rays());
    assert_eq!(plan.dispatch_order(), vec![3, 2, 1, 0]);
    // Offsets tile the buffers with no gaps or overlaps.
    let mut ray_cursor = 0;
    for level in &plan.levels {
        assert_eq!(level.ray_offset, ray_cursor);
        ray_cursor += level.ray_count();
    }
    assert_eq!(plan.ray_buffer_bytes(), plan.total_rays() * 16);
    // Config blocks: top level has no upper, others chain.
    let top = plan.level_config_vec4s(3);
    assert_eq!(top[3][3], -1.0);
    let level0 = plan.level_config_vec4s(0);
    assert_eq!(level0[3][3], plan.levels[1].ray_offset as f32);
    assert_eq!(level0[6][1], 1.0); // trilinear fix flag
    assert_eq!(
        plan.config_bytes().len(),
        plan.levels.len() * LEVEL_CONFIG_VEC4S * 16
    );
}

#[test]
fn gpu_plan_rejects_bad_settings() {
    let mesh = room_mesh();
    let baked = voxelise_mesh(&mesh, VoxeliseSettings::fit(&mesh, 0.25, 4));
    let atlas = pack_brick_grid(&baked.grid);
    let base = Cascade3Settings::default();
    assert!(matches!(
        GpuCascadePlan::new(Cascade3Settings { levels: 0, ..base }, &atlas, 0.9, 1.0),
        Err(GpuPlanError::InvalidLevels { .. })
    ));
    assert!(matches!(
        GpuCascadePlan::new(
            Cascade3Settings {
                base_octa_res: 64,
                ..base
            },
            &atlas,
            0.9,
            1.0
        ),
        Err(GpuPlanError::InvalidOctaRes { .. })
    ));
    assert!(matches!(
        GpuCascadePlan::new(
            Cascade3Settings {
                base_spacing: 0.01,
                bounds_min: Vec3::splat(-100.0),
                bounds_max: Vec3::splat(100.0),
                ..base
            },
            &atlas,
            0.9,
            1.0
        ),
        Err(GpuPlanError::TooManyRays { .. }) | Err(GpuPlanError::TooManyProbes { .. })
    ));
}
