use std::path::{Path, PathBuf};

use tork_import::{
    import_glb_bytes, import_gltf_str, import_obj_str, import_path, ImportError, ImportOptions,
};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

#[test]
fn obj_cube_with_mtl_materials() {
    let scene = import_path(&fixture("cube.obj"), &ImportOptions::default()).unwrap();
    assert_eq!(scene.source_format, "obj");
    // Two material runs -> two meshes, 12 triangles total.
    assert_eq!(scene.meshes.len(), 2);
    assert_eq!(scene.total_triangles(), 12);
    assert_eq!(scene.materials.len(), 2);

    let red = &scene.materials[0];
    assert_eq!(red.name, "CubeRed");
    assert_eq!(red.base_color, [0.8, 0.1, 0.1, 0.9]);
    assert_eq!(red.base_color_texture.as_deref(), Some("cube_red.png"));
    // Ns 96 -> sqrt(2/98) ~= 0.143.
    assert!((red.roughness - 0.1429).abs() < 0.001, "{}", red.roughness);

    let blue_mesh = &scene.meshes[1];
    assert_eq!(blue_mesh.material, Some(1));
    assert_eq!(blue_mesh.triangle_count(), 8);
    // Dedup: 4 quads x 4 corners, all distinct (pos,uv,normal) tuples.
    assert_eq!(blue_mesh.positions.len(), 16);
    assert_eq!(blue_mesh.normals.len(), 16);
    assert_eq!(blue_mesh.uvs.len(), 16);
    let (lo, hi) = blue_mesh.bounds().unwrap();
    assert_eq!(lo, [0.0, 0.0, 0.0]);
    assert_eq!(hi, [1.0, 1.0, 1.0]);
}

#[test]
fn obj_negative_indices_polygon_and_generated_normals() {
    // Pentagon fan, relative indices, no normals/uvs in source.
    let text = "\
v 0 0 0
v 1 0 0
v 2 1 0
v 1 2 0
v 0 1 0
f -5 -4 -3 -2 -1
";
    let scene = import_obj_str(text, None, &ImportOptions::default()).unwrap();
    let mesh = &scene.meshes[0];
    assert_eq!(mesh.triangle_count(), 3);
    assert_eq!(mesh.positions.len(), 5);
    assert!(mesh.uvs.is_empty());
    // Generated smooth normals: flat pentagon in XY -> +Z.
    assert_eq!(mesh.normals.len(), 5);
    for n in &mesh.normals {
        assert!((n[2] - 1.0).abs() < 1e-6, "{n:?}");
    }
}

#[test]
fn obj_groups_split_meshes_and_flip_uv() {
    let text = "\
o First
v 0 0 0
v 1 0 0
v 0 1 0
vt 0 0.25
vt 1 0
vt 0 1
f 1/1 2/2 3/3
o Second
f 1 3 2
";
    let options = ImportOptions {
        flip_uv_v: true,
        ..ImportOptions::default()
    };
    let scene = import_obj_str(text, None, &options).unwrap();
    assert_eq!(scene.meshes.len(), 2);
    assert_eq!(scene.meshes[0].name, "First");
    assert_eq!(scene.meshes[1].name, "Second");
    assert_eq!(scene.meshes[0].uvs[0], [0.0, 0.75]);
    assert_eq!(scene.nodes.len(), 2);
}

#[test]
fn obj_errors_are_reported() {
    let bad_index = "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 9\n";
    assert!(matches!(
        import_obj_str(bad_index, None, &ImportOptions::default()),
        Err(ImportError::Parse(_))
    ));
    assert!(import_obj_str("# empty\n", None, &ImportOptions::default()).is_err());
}

#[test]
fn gltf_quad_embedded_buffer() {
    let scene = import_path(&fixture("quad.gltf"), &ImportOptions::default()).unwrap();
    assert_eq!(scene.source_format, "gltf");
    assert_eq!(scene.meshes.len(), 1);
    let mesh = &scene.meshes[0];
    assert_eq!(mesh.name, "Quad");
    assert_eq!(mesh.positions.len(), 4);
    assert_eq!(mesh.triangle_count(), 2);
    assert_eq!(mesh.indices, vec![0, 1, 2, 0, 2, 3]);
    assert_eq!(mesh.normals[0], [0.0, 0.0, 1.0]);
    assert_eq!(mesh.uvs[2], [1.0, 1.0]);

    let material = &scene.materials[0];
    assert_eq!(material.name, "QuadMat");
    assert_eq!(material.base_color, [0.8, 0.2, 0.1, 1.0]);
    assert_eq!(material.metallic, 0.25);
    assert_eq!(material.roughness, 0.6);
    assert_eq!(material.base_color_texture.as_deref(), Some("quad.png"));

    // Node TRS composed to column-major: scale 2, translation column.
    let node = &scene.nodes[0];
    assert_eq!(node.name, "QuadNode");
    assert_eq!(node.meshes, vec![0]);
    assert_eq!(node.transform[0], 2.0);
    assert_eq!(node.transform[5], 2.0);
    assert_eq!(node.transform[10], 2.0);
    assert_eq!(&node.transform[12..15], &[1.5, 2.0, 3.0]);
}

#[test]
fn gltf_external_buffer_and_normalized_uvs() {
    // Interleaved position+uv (byteStride), normalized u8 uvs,
    // external .bin buffer, no indices, no normals.
    let dir = std::env::temp_dir().join(format!("tork_import_test_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut bin = Vec::new();
    for (pos, uv) in [
        ([0.0f32, 0.0, 0.0], [0u8, 0]),
        ([1.0, 0.0, 0.0], [255, 0]),
        ([0.0, 1.0, 0.0], [0, 255]),
    ] {
        for c in pos {
            bin.extend_from_slice(&c.to_le_bytes());
        }
        bin.extend_from_slice(&uv);
        bin.extend_from_slice(&[0, 0]); // padding to stride 16
    }
    std::fs::write(dir.join("tri.bin"), &bin).unwrap();
    let text = format!(
        r#"{{
          "asset": {{"version": "2.0"}},
          "meshes": [{{"name": "Tri", "primitives": [
            {{"attributes": {{"POSITION": 0, "TEXCOORD_0": 1}}}}]}}],
          "accessors": [
            {{"bufferView": 0, "byteOffset": 0, "componentType": 5126, "count": 3, "type": "VEC3"}},
            {{"bufferView": 0, "byteOffset": 12, "componentType": 5121, "count": 3, "type": "VEC2", "normalized": true}}],
          "bufferViews": [{{"buffer": 0, "byteOffset": 0, "byteLength": {}, "byteStride": 16}}],
          "buffers": [{{"byteLength": {}, "uri": "tri.bin"}}]
        }}"#,
        bin.len(),
        bin.len()
    );
    let scene = import_gltf_str(&text, Some(&dir), &ImportOptions::default()).unwrap();
    let mesh = &scene.meshes[0];
    assert_eq!(mesh.indices, vec![0, 1, 2]);
    assert_eq!(mesh.uvs[1], [1.0, 0.0]);
    assert_eq!(mesh.uvs[2], [0.0, 1.0]);
    assert!((mesh.normals[0][2] - 1.0).abs() < 1e-6);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn glb_container_round_trip() {
    // Build a minimal GLB in code: JSON chunk + BIN chunk.
    let mut bin = Vec::new();
    for p in [[0.0f32, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]] {
        for c in p {
            bin.extend_from_slice(&c.to_le_bytes());
        }
    }
    for i in [0u32, 1, 2] {
        bin.extend_from_slice(&i.to_le_bytes());
    }
    let json = format!(
        r#"{{"asset":{{"version":"2.0"}},"meshes":[{{"name":"GlbTri","primitives":[{{"attributes":{{"POSITION":0}},"indices":1}}]}}],"accessors":[{{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"}},{{"bufferView":1,"componentType":5125,"count":3,"type":"SCALAR"}}],"bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":36}},{{"buffer":0,"byteOffset":36,"byteLength":12}}],"buffers":[{{"byteLength":{}}}]}}"#,
        bin.len()
    );
    let mut json_bytes = json.into_bytes();
    while json_bytes.len() % 4 != 0 {
        json_bytes.push(b' ');
    }
    while bin.len() % 4 != 0 {
        bin.push(0);
    }
    let total = 12 + 8 + json_bytes.len() + 8 + bin.len();
    let mut glb = Vec::new();
    glb.extend_from_slice(b"glTF");
    glb.extend_from_slice(&2u32.to_le_bytes());
    glb.extend_from_slice(&(total as u32).to_le_bytes());
    glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    glb.extend_from_slice(b"JSON");
    glb.extend_from_slice(&json_bytes);
    glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    glb.extend_from_slice(b"BIN\0");
    glb.extend_from_slice(&bin);

    let scene = import_glb_bytes(&glb, &ImportOptions::default()).unwrap();
    assert_eq!(scene.source_format, "glb");
    assert_eq!(scene.meshes[0].name, "GlbTri");
    assert_eq!(scene.meshes[0].positions[1], [2.0, 0.0, 0.0]);
    assert_eq!(scene.total_triangles(), 1);

    assert!(import_glb_bytes(b"not a glb", &ImportOptions::default()).is_err());
}

#[test]
fn gltf_sparse_accessor_is_unsupported_not_misread() {
    let text = r#"{
      "asset": {"version": "2.0"},
      "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
      "accessors": [{"componentType": 5126, "count": 3, "type": "VEC3",
                     "sparse": {"count": 1, "indices": {"bufferView": 0, "componentType": 5123},
                                "values": {"bufferView": 0}}}],
      "bufferViews": [{"buffer": 0, "byteLength": 4}],
      "buffers": [{"byteLength": 4, "uri": "data:application/octet-stream;base64,AAAAAA=="}]
    }"#;
    assert!(matches!(
        import_gltf_str(text, None, &ImportOptions::default()),
        Err(ImportError::Unsupported(_))
    ));
}

#[cfg(not(feature = "assimp"))]
#[test]
fn unknown_format_without_assimp_is_honest_error() {
    let err = import_path(Path::new("model.fbx"), &ImportOptions::default()).unwrap_err();
    assert!(matches!(err, ImportError::Unsupported(_)), "{err}");
}

/// Assimp backend end-to-end. Requires libassimp at link time
/// (ASSIMP_LIB_DIR); run with `--features assimp`.
#[cfg(feature = "assimp")]
#[test]
fn assimp_imports_obj_and_stl() {
    let scene =
        tork_import::import_assimp_path(&fixture("cube.obj"), &ImportOptions::default()).unwrap();
    assert_eq!(scene.source_format, "assimp:obj");
    assert_eq!(scene.total_triangles(), 12);
    assert!(scene
        .materials
        .iter()
        .any(|m| m.name == "CubeRed" && m.base_color_texture.is_some()));
    assert!(!scene.nodes.is_empty());

    // STL is a format the native core does not cover: proof the
    // Assimp path earns its keep.
    let dir = std::env::temp_dir().join(format!("tork_import_stl_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let stl = dir.join("tri.stl");
    std::fs::write(
        &stl,
        "solid tri\n facet normal 0 0 1\n  outer loop\n   vertex 0 0 0\n   vertex 1 0 0\n   vertex 0 1 0\n  endloop\n endfacet\nendsolid tri\n",
    )
    .unwrap();
    let scene = import_path(&stl, &ImportOptions::default()).unwrap();
    assert_eq!(scene.source_format, "assimp:stl");
    assert_eq!(scene.total_triangles(), 1);
    assert_eq!(scene.meshes[0].normals.len(), 3);
    std::fs::remove_dir_all(&dir).ok();
}
