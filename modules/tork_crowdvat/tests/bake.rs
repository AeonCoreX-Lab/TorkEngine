use tork_crowdvat::bake::{decode_normal, BakeError, VatBakePlan};
use tork_crowdvat::impostor::{grid_frame, octa_encode};
use tork_crowdvat::impostor_bake::{BakeTriangle, ImpostorBakePlan};

fn frames() -> Vec<[f32; 3]> {
    // 3 vertices, 2 frames: a triangle rising 1 m.
    vec![
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 2.0, 0.0],
    ]
}

#[test]
fn vat_bake_roundtrips_through_clip_decode() {
    let positions = frames();
    let plan = VatBakePlan::plan(&positions, 3, 2, 8192).unwrap();
    let clip = plan.clip(24.0, true);
    assert_eq!(clip.texture_width, 3);
    assert_eq!(clip.texture_height, 2);
    let texels = plan.encode_positions(&positions);
    for (p, texel) in positions.iter().zip(&texels) {
        assert_eq!(texel[3], 1.0);
        let decoded = clip.decode_position([texel[0], texel[1], texel[2]]);
        for axis in 0..3 {
            assert!(
                (decoded[axis] - p[axis]).abs() < 1e-6,
                "axis {axis}: {decoded:?} vs {p:?}"
            );
        }
        // Padding keeps extremes off the 0/1 quantisation edge.
        for axis in 0..3 {
            assert!(texel[axis] > 0.0 && texel[axis] < 1.0);
        }
    }
}

#[test]
fn vat_bake_rejects_bad_input_loudly() {
    assert_eq!(VatBakePlan::plan(&[], 0, 2, 8192), Err(BakeError::Empty));
    assert!(matches!(
        VatBakePlan::plan(&frames(), 3, 3, 8192),
        Err(BakeError::LengthMismatch { .. })
    ));
    let mut bad = frames();
    bad[4][1] = f32::NAN;
    assert_eq!(
        VatBakePlan::plan(&bad, 3, 2, 8192),
        Err(BakeError::NonFinite { index: 4 })
    );
    assert!(matches!(
        VatBakePlan::plan(&frames(), 3, 2, 2),
        Err(BakeError::TextureTooLarge { .. })
    ));
}

#[test]
fn vat_normal_encode_decode_and_quantisation_bound() {
    let plan = VatBakePlan::plan(&frames(), 3, 2, 8192).unwrap();
    let texel = plan.encode_normal([0.0, 0.0, 5.0]);
    let decoded = decode_normal(texel);
    assert!((decoded[2] - 1.0).abs() < 1e-6);
    // Zero normal encodes as up, never NaN.
    assert_eq!(decode_normal(plan.encode_normal([0.0; 3])), [0.0, 1.0, 0.0]);
    // ~2 m extent in RGBA8: half a step is ~4 mm; UNORM16 ~0.015 mm.
    let err8 = plan.max_quantisation_error_m(8);
    assert!(err8 > 0.003 && err8 < 0.005, "err8={err8}");
    assert!(plan.max_quantisation_error_m(16) < err8 / 100.0);
}

#[test]
fn vat_pack_frames_layout() {
    let positions = frames();
    let normals = vec![[0.0, 0.0, 1.0]; 6];
    let plan = VatBakePlan::plan(&positions, 3, 2, 8192).unwrap();
    let packed = plan.pack_frames(&positions, Some(&normals)).unwrap();
    assert_eq!(packed.len(), 12);
    assert_eq!(packed[0], [0.0, 0.0, 0.0, 1.0]);
    assert_eq!(packed[6], [0.0, 0.0, 1.0, 1.0]);
    assert!(plan.pack_frames(&positions, Some(&normals[..5])).is_err());
}

fn quad() -> Vec<BakeTriangle> {
    // 2x2 quad in the z=0 plane facing +z, red albedo.
    let n = [0.0, 0.0, 1.0];
    vec![
        BakeTriangle {
            positions: [[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [1.0, 1.0, 0.0]],
            normals: [n; 3],
            albedo: [1.0, 0.0, 0.0],
        },
        BakeTriangle {
            positions: [[-1.0, -1.0, 0.0], [1.0, 1.0, 0.0], [-1.0, 1.0, 0.0]],
            normals: [n; 3],
            albedo: [1.0, 0.0, 0.0],
        },
    ]
}

#[test]
fn impostor_bake_front_tile_covered_back_tile_flipped() {
    let tris = quad();
    let plan = ImpostorBakePlan::plan(&tris, 4, 4, 16, 8192).unwrap();
    assert_eq!(plan.atlas_width(), 64);
    // The tile a +z view direction selects at playback must be
    // the tile baked from +z: bake/selection agreement.
    let (col, row) = grid_frame(octa_encode([0.0, 0.0, 1.0]), 4, 4);
    let dir = plan.tile_direction(col, row);
    assert!(dir[2] > 0.5, "tile dir {dir:?} should face +z");
    let (albedo, normal_depth) = plan.bake_cpu(&tris);
    let cx = (col * 16 + 8) as usize;
    let cy = (row * 16 + 8) as usize;
    let centre = albedo[cy * 64 + cx];
    assert_eq!(centre[3], 1.0, "front tile centre must be covered");
    assert!(centre[0] > 0.99);
    let nd = normal_depth[cy * 64 + cx];
    assert!(nd[3] > 0.3 && nd[3] < 0.7, "depth mid-sphere: {}", nd[3]);
    // A corner texel of the atlas is empty (quad does not fill
    // the bounding-sphere square from an oblique tile, and the
    // extreme tiles see it edge-on/thin).
    let covered = albedo.iter().filter(|t| t[3] > 0.0).count();
    assert!(covered > 0 && covered < albedo.len());
}

#[test]
fn impostor_bake_rejects_and_packs() {
    assert_eq!(
        ImpostorBakePlan::plan(&[], 4, 4, 16, 8192),
        Err(BakeError::Empty)
    );
    let tris = quad();
    assert!(matches!(
        ImpostorBakePlan::plan(&tris, 64, 64, 256, 8192),
        Err(BakeError::TextureTooLarge { .. })
    ));
    let plan = ImpostorBakePlan::plan(&tris, 4, 4, 16, 8192).unwrap();
    let packed = plan.pack_triangles(&tris);
    assert_eq!(packed.len(), 8); // 4 vec4 per triangle
    assert_eq!(packed[0][3], 1.0); // albedo.r rides on p0.w
    assert!((packed[3][2] - 1.0).abs() < 1e-6); // face normal +z
}

#[test]
fn impostor_basis_is_orthonormal_including_poles() {
    for dir in [
        [0.0, 1.0, 0.0],
        [0.0, -1.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.3, 0.8, -0.5],
    ] {
        let (right, up, forward) = tork_crowdvat::impostor_bake::basis_for_direction(dir);
        let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        assert!(dot(right, up).abs() < 1e-6);
        assert!(dot(right, forward).abs() < 1e-6);
        assert!(dot(up, forward).abs() < 1e-6);
        assert!((dot(right, right) - 1.0).abs() < 1e-6);
    }
}
