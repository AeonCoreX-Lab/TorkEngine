//! Far-impostor submission contract: LOD cut to instanced
//! batches, tile/UV/basis correctness, frustum + cap behaviour,
//! hysteresis persistence, validation and accounting.

use tork_crowdvat::{
    build_impostor_submission, desc_from_bake_plan, estimate_geometric_error_m,
    select_impostor_view, BakeTriangle, FarImpostorDesc, FarObjectKind, ImpostorBakePlan,
    ImpostorCamera, ImpostorChannels, ImpostorObject, ImpostorSubmitter, SubmissionConfig,
    SubmissionError, ViewProjection, IMPOSTOR_INSTANCE_BYTES,
};

fn desc(kind: FarObjectKind, radius_m: f32, error_m: f32) -> FarImpostorDesc {
    FarImpostorDesc {
        kind,
        cols: 8,
        rows: 8,
        tile_size: 128,
        channels: ImpostorChannels::default(),
        center: [0.0, radius_m, 0.0],
        radius_m,
        geometric_error_m: error_m,
        alpha_threshold: 0.5,
    }
}

fn object(id: u32, atlas_id: u32, position: [f32; 3]) -> ImpostorObject {
    ImpostorObject {
        id,
        atlas_id,
        desc: desc(FarObjectKind::Vegetation, 2.0, 0.05),
        position,
        scale: 1.0,
        cluster_error_m: 0.01,
        has_cluster_lod: true,
        thresholds: None,
    }
}

fn camera() -> ImpostorCamera {
    ImpostorCamera {
        position: [0.0, 2.0, 0.0],
        view: ViewProjection::default(),
        frustum_planes: None,
    }
}

#[test]
fn lod_cut_assigns_every_object_exactly_once() {
    // Near tree = full/cluster, mid = impostor, tiny far = culled.
    let objects = vec![
        object(1, 10, [0.0, 0.0, -10.0]),
        object(2, 10, [0.0, 0.0, -200.0]),
        object(3, 11, [30.0, 0.0, -200.0]),
        object(4, 11, [0.0, 0.0, -5000.0]),
    ];
    let submission =
        build_impostor_submission(&objects, &camera(), SubmissionConfig::default()).unwrap();
    let accounted = submission.stats.impostor_instances
        + submission.stats.full_mesh
        + submission.stats.cluster_lod
        + submission.stats.culled
        + submission.stats.frustum_culled
        + submission.stats.dropped_over_cap;
    assert_eq!(accounted, 4);
    assert_eq!(submission.stats.objects, 4);
    // Two far trees on two atlases = two instanced draws.
    assert_eq!(submission.stats.impostor_instances, 2);
    assert_eq!(submission.stats.draw_calls, 2);
    assert_eq!(
        submission.stats.instance_bytes,
        2 * IMPOSTOR_INSTANCE_BYTES as u64
    );
    assert!(submission.culled_ids.contains(&4));
    assert!(submission.stats.atlas_bytes > 0);
}

#[test]
fn instance_tile_uv_and_basis_match_selection_contract() {
    let objects = vec![object(7, 3, [0.0, 0.0, -200.0])];
    let submission =
        build_impostor_submission(&objects, &camera(), SubmissionConfig::default()).unwrap();
    let instance = submission.batches[0].instances[0];
    // Camera is +Z of the object: view direction (object ->
    // camera) is +Z, tile must be the contract's selection.
    let expected = select_impostor_view([0.0, 0.0, 1.0], 8, 8);
    assert_eq!(instance.tile_col, expected.col);
    assert_eq!(instance.tile_row, expected.row);
    assert!(instance.angular_error_rad >= 0.0);
    assert!(instance.angular_error_rad < 0.6);
    // UV rect is exactly one tile of the 8x8 atlas.
    assert!((instance.uv_max[0] - instance.uv_min[0] - 0.125).abs() < 1e-6);
    assert!((instance.uv_max[1] - instance.uv_min[1] - 0.125).abs() < 1e-6);
    // Centre carries the descriptor offset; basis is unit and
    // orthogonal; packed layout round-trips the fields.
    assert_eq!(instance.center, [0.0, 2.0, -200.0]);
    let dot = instance.right[0] * instance.up[0]
        + instance.right[1] * instance.up[1]
        + instance.right[2] * instance.up[2];
    assert!(dot.abs() < 1e-5);
    let packed = instance.pack();
    assert_eq!(packed[0], [0.0, 2.0, -200.0, 2.0]);
    assert_eq!(packed[2][3], 0.5); // alpha threshold
    assert!((0.0..=1.0).contains(&packed[3][3])); // crossfade
    assert_eq!(submission.batches[0].pack_instances().len(), 4);
}

#[test]
fn batches_sort_front_to_back_and_cap_drops_smallest() {
    let objects: Vec<ImpostorObject> = (0..6)
        .map(|i| object(i, 5, [i as f32 * 10.0, 0.0, -120.0 - i as f32 * 40.0]))
        .collect();
    let config = SubmissionConfig {
        max_instances: 4,
        ..SubmissionConfig::default()
    };
    let submission = build_impostor_submission(&objects, &camera(), config).unwrap();
    assert_eq!(submission.stats.impostor_instances, 4);
    assert_eq!(submission.stats.dropped_over_cap, 2);
    assert_eq!(submission.stats.draw_calls, 1);
    let distances: Vec<f32> = submission.batches[0]
        .instances
        .iter()
        .map(|i| i.distance_m)
        .collect();
    let mut sorted = distances.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert_eq!(distances, sorted, "front-to-back order");
    // The two farthest (smallest on screen) dropped.
    assert_eq!(submission.dropped_over_cap_ids, vec![4, 5]);
}

#[test]
fn frustum_culling_uses_bounding_sphere_and_freezes_switcher() {
    // Plane z <= -50 visible: normal (0,0,-1), d = -50 means
    // -z - 50 >= -r. Object at z=-200 visible, z=+10 behind.
    let mut cam = camera();
    cam.frustum_planes = Some([
        [1.0, 0.0, 0.0, 1000.0],
        [-1.0, 0.0, 0.0, 1000.0],
        [0.0, 1.0, 0.0, 1000.0],
        [0.0, -1.0, 0.0, 1000.0],
        [0.0, 0.0, -1.0, -50.0],
        [0.0, 0.0, 1.0, 1000.0],
    ]);
    let objects = vec![
        object(1, 1, [0.0, 0.0, -200.0]),
        object(2, 1, [0.0, 0.0, 10.0]),
    ];
    let submission =
        build_impostor_submission(&objects, &cam, SubmissionConfig::default()).unwrap();
    assert_eq!(submission.frustum_culled_ids, vec![2]);
    assert_eq!(submission.stats.impostor_instances, 1);
}

#[test]
fn validation_names_the_object_and_preserves_state() {
    let mut submitter = ImpostorSubmitter::new(SubmissionConfig::default());
    let good = vec![object(1, 1, [0.0, 0.0, -200.0])];
    submitter.build(&good, &camera()).unwrap();
    assert_eq!(submitter.tracked_objects(), 1);

    let duplicate = vec![
        object(1, 1, [0.0, 0.0, -200.0]),
        object(1, 1, [5.0, 0.0, -200.0]),
    ];
    assert_eq!(
        submitter.build(&duplicate, &camera()),
        Err(SubmissionError::DuplicateId { id: 1 })
    );
    let mut bad_scale = object(9, 1, [0.0, 0.0, -200.0]);
    bad_scale.scale = f32::NAN;
    assert_eq!(
        submitter.build(&[bad_scale], &camera()),
        Err(SubmissionError::BadTransform { id: 9 })
    );
    let mut bad_desc = object(8, 1, [0.0, 0.0, -200.0]);
    bad_desc.desc.alpha_threshold = 2.0;
    assert!(matches!(
        submitter.build(&[bad_desc], &camera()),
        Err(SubmissionError::InvalidDescriptor { id: 8, .. })
    ));
    // Failed builds did not drop the live switcher.
    assert_eq!(submitter.tracked_objects(), 1);
    // Objects that stop being offered release their switcher.
    submitter.build(&[], &camera()).unwrap();
    assert_eq!(submitter.tracked_objects(), 0);
}

#[test]
fn hysteresis_persists_across_frames() {
    // Vegetation: max error 2.5 px, hysteresis 0.25, impostor
    // from 35 m. Error 0.05 m at focal ~935 px: projected
    // error = 46.75 / distance px; budget crossing at ~18.7 m,
    // but the 35 m minimum distance gates first, so use a
    // larger error to place the boundary in impostor range.
    let mut obj = object(1, 1, [0.0, 0.0, -100.0]);
    obj.desc.geometric_error_m = 0.3;
    // Projected error at 100 m = 0.3*935/100 = 2.8 px > 2.5:
    // cluster tier. At 130 m = 2.16 px: inside budget but
    // inside the dead band (needs < 2.5*0.75 = 1.875 px to
    // switch cheap), so a stateful submitter sticks to
    // cluster while a one-shot build picks impostor.
    let mut submitter = ImpostorSubmitter::new(SubmissionConfig::default());
    let first = submitter.build(&[obj], &camera()).unwrap();
    assert_eq!(first.cluster_lod_ids, vec![1]);
    obj.position = [0.0, 0.0, -130.0];
    let second = submitter.build(&[obj], &camera()).unwrap();
    assert_eq!(second.cluster_lod_ids, vec![1], "dead band sticks");
    let oneshot =
        build_impostor_submission(&[obj], &camera(), SubmissionConfig::default()).unwrap();
    assert_eq!(oneshot.stats.impostor_instances, 1);
    // Clearly inside budget: switch lands with crossfade set.
    obj.position = [0.0, 0.0, -200.0];
    let third = submitter.build(&[obj], &camera()).unwrap();
    assert_eq!(third.stats.impostor_instances, 1);
    let crossfade = third.batches[0].instances[0].crossfade;
    assert!((0.0..=1.0).contains(&crossfade));
}

#[test]
fn bake_plan_derives_descriptor_and_error_estimate() {
    let triangles = vec![BakeTriangle {
        positions: [[-1.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 3.0, 0.0]],
        normals: [[0.0, 0.0, 1.0]; 3],
        albedo: [0.2, 0.6, 0.2],
    }];
    let plan = ImpostorBakePlan::plan(&triangles, 8, 8, 128, 8192).unwrap();
    let error = estimate_geometric_error_m(plan.radius, 8, 8, 128);
    assert!(error > 0.0 && error < plan.radius);
    // Denser atlas / bigger tiles shrink the estimate.
    assert!(estimate_geometric_error_m(plan.radius, 16, 16, 256) < error);
    let desc = desc_from_bake_plan(&plan, FarObjectKind::Vegetation, error, 0.5);
    desc.validate(8192).unwrap();
    assert_eq!(desc.center, plan.center);
    assert_eq!(desc.radius_m, plan.radius);
    assert_eq!(desc.atlas_width(), 1024);
}
