//! glTF 2.0 (`.gltf` JSON and `.glb` binary) importer, native Rust.
//!
//! Covers: buffers (embedded base64 `data:` URIs, external `.bin`
//! files, the GLB binary chunk), buffer views with byte stride
//! (interleaved attributes), accessors of every component type with
//! normalized-integer conversion, mesh primitives (POSITION, NORMAL,
//! TEXCOORD_0, indices; triangle list/strip/fan), PBR metallic-
//! roughness materials with base-colour texture reference, and the
//! node graph (matrix or TRS transforms, composed to column-major).
//!
//! Not imported (honest limits): skins, animations, morph targets,
//! cameras, lights, sparse accessors (rejected with an error rather
//! than silently misread), additional UV sets / vertex colours /
//! tangents. Those belong to later pipeline stages; the Assimp
//! backend also does not surface them into `Scene` yet.

use std::path::Path;

use crate::base64;
use crate::json::{self, Value};
use crate::normals;
use crate::scene::{
    ImportError, ImportOptions, ImportResult, Material, Mesh, Node, Scene,
};

/// Import glTF JSON text. `base_dir` resolves external buffer URIs.
pub fn import_gltf_str(
    text: &str,
    base_dir: Option<&Path>,
    options: &ImportOptions,
) -> ImportResult<Scene> {
    let root = json::parse(text)?;
    import_gltf_value(&root, base_dir, None, "gltf", options)
}

/// Import a binary glTF (GLB) container.
pub fn import_glb_bytes(bytes: &[u8], options: &ImportOptions) -> ImportResult<Scene> {
    // Header: magic "glTF", version, length. Then chunks:
    // (length, type, payload); JSON chunk first, BIN chunk optional.
    if bytes.len() < 12 || &bytes[0..4] != b"glTF" {
        return Err(ImportError::Parse("GLB: bad magic".into()));
    }
    let version = u32_at(bytes, 4)?;
    if version != 2 {
        return Err(ImportError::Unsupported(format!(
            "GLB version {version} (only glTF 2.0 supported)"
        )));
    }
    let mut json_text: Option<String> = None;
    let mut bin: Option<&[u8]> = None;
    let mut offset = 12usize;
    while offset + 8 <= bytes.len() {
        let length = u32_at(bytes, offset)? as usize;
        let kind = &bytes[offset + 4..offset + 8];
        let start = offset + 8;
        let end = start
            .checked_add(length)
            .filter(|&e| e <= bytes.len())
            .ok_or_else(|| ImportError::Parse("GLB: chunk overruns file".into()))?;
        match kind {
            b"JSON" => {
                json_text = Some(
                    String::from_utf8(bytes[start..end].to_vec())
                        .map_err(|_| ImportError::Parse("GLB: JSON chunk is not UTF-8".into()))?,
                );
            }
            b"BIN\0" => bin = Some(&bytes[start..end]),
            _ => {} // Unknown chunks are skipped per spec.
        }
        offset = end;
    }
    let text = json_text.ok_or_else(|| ImportError::Parse("GLB: missing JSON chunk".into()))?;
    let root = json::parse(&text)?;
    import_gltf_value(&root, None, bin, "glb", options)
}

fn u32_at(bytes: &[u8], offset: usize) -> ImportResult<u32> {
    bytes
        .get(offset..offset + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| ImportError::Parse("GLB: truncated".into()))
}

fn import_gltf_value(
    root: &Value,
    base_dir: Option<&Path>,
    glb_bin: Option<&[u8]>,
    format: &str,
    options: &ImportOptions,
) -> ImportResult<Scene> {
    let version = root
        .get("asset")
        .and_then(|a| a.get("version"))
        .and_then(Value::as_str)
        .unwrap_or("");
    if !version.starts_with("2.") {
        return Err(ImportError::Unsupported(format!(
            "glTF asset version '{version}' (only 2.x supported)"
        )));
    }

    let buffers = load_buffers(root, base_dir, glb_bin)?;
    let mut scene = Scene {
        source_format: format.to_string(),
        ..Scene::default()
    };

    // Materials first: meshes reference them by index.
    if let Some(materials) = root.get("materials").and_then(Value::as_array) {
        for (i, m) in materials.iter().enumerate() {
            scene.materials.push(parse_material(root, m, i));
        }
    }

    // Meshes: one Scene mesh per glTF primitive. Remember where each
    // glTF mesh's primitives landed so nodes can reference them.
    let mut mesh_primitives: Vec<Vec<usize>> = Vec::new();
    if let Some(meshes) = root.get("meshes").and_then(Value::as_array) {
        for (i, gltf_mesh) in meshes.iter().enumerate() {
            let name = gltf_mesh
                .get("name")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| format!("mesh{i}"));
            let primitives = gltf_mesh
                .get("primitives")
                .and_then(Value::as_array)
                .ok_or_else(|| ImportError::Parse(format!("glTF mesh '{name}': no primitives")))?;
            let mut landed = Vec::new();
            for (p, primitive) in primitives.iter().enumerate() {
                let prim_name = if primitives.len() == 1 {
                    name.clone()
                } else {
                    format!("{name}#{p}")
                };
                let mesh = parse_primitive(root, &buffers, primitive, prim_name, options)?;
                landed.push(scene.meshes.len());
                scene.meshes.push(mesh);
            }
            mesh_primitives.push(landed);
        }
    }

    if scene.meshes.is_empty() {
        return Err(ImportError::Parse("glTF contains no meshes".into()));
    }

    // Nodes.
    if let Some(nodes) = root.get("nodes").and_then(Value::as_array) {
        for node in nodes {
            let meshes = node
                .get("mesh")
                .and_then(Value::as_usize)
                .and_then(|m| mesh_primitives.get(m).cloned())
                .unwrap_or_default();
            let children = node
                .get("children")
                .and_then(Value::as_array)
                .map(|c| c.iter().filter_map(Value::as_usize).collect())
                .unwrap_or_default();
            scene.nodes.push(Node {
                name: node
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                meshes,
                transform: node_transform(node),
                children,
            });
        }
    }

    scene.validate()?;
    Ok(scene)
}

fn load_buffers(
    root: &Value,
    base_dir: Option<&Path>,
    glb_bin: Option<&[u8]>,
) -> ImportResult<Vec<Vec<u8>>> {
    let mut buffers = Vec::new();
    let Some(defs) = root.get("buffers").and_then(Value::as_array) else {
        return Ok(buffers);
    };
    for (i, def) in defs.iter().enumerate() {
        match def.get("uri").and_then(Value::as_str) {
            None => {
                // GLB binary chunk (only buffer 0 may omit the URI).
                let bin = glb_bin.ok_or_else(|| {
                    ImportError::Parse(format!("glTF buffer {i}: no URI and no GLB chunk"))
                })?;
                buffers.push(bin.to_vec());
            }
            Some(uri) if uri.starts_with("data:") => {
                let payload = uri
                    .split_once(";base64,")
                    .map(|(_, p)| p)
                    .ok_or_else(|| {
                        ImportError::Unsupported(format!(
                            "glTF buffer {i}: data URI is not base64"
                        ))
                    })?;
                buffers.push(base64::decode(payload)?);
            }
            Some(uri) => {
                let dir = base_dir.ok_or_else(|| {
                    ImportError::Io(format!(
                        "glTF buffer {i}: external URI '{uri}' but no base directory"
                    ))
                })?;
                // URIs are percent-encoded paths; decode %XX minimally.
                let path = dir.join(percent_decode(uri));
                buffers.push(std::fs::read(&path).map_err(|e| {
                    ImportError::Io(format!("glTF buffer {}: {e}", path.display()))
                })?);
            }
        }
    }
    Ok(buffers)
}

fn percent_decode(uri: &str) -> String {
    let bytes = uri.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
            if let Ok(v) = u8::from_str_radix(hex, 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_material(root: &Value, def: &Value, index: usize) -> Material {
    let mut material = Material {
        name: def
            .get("name")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| format!("material{index}")),
        ..Material::default()
    };
    if let Some(pbr) = def.get("pbrMetallicRoughness") {
        if let Some(factor) = pbr.get("baseColorFactor").and_then(Value::as_array) {
            for (slot, value) in material.base_color.iter_mut().zip(factor) {
                if let Some(v) = value.as_f64() {
                    *slot = v as f32;
                }
            }
        }
        if let Some(v) = pbr.get("metallicFactor").and_then(Value::as_f64) {
            material.metallic = v as f32;
        }
        if let Some(v) = pbr.get("roughnessFactor").and_then(Value::as_f64) {
            material.roughness = v as f32;
        }
        if let Some(texture) = pbr
            .get("baseColorTexture")
            .and_then(|t| t.get("index"))
            .and_then(Value::as_usize)
        {
            material.base_color_texture = texture_image_name(root, texture);
        }
    }
    material
}

/// Resolve texture -> image -> uri/name for the texture reference.
fn texture_image_name(root: &Value, texture: usize) -> Option<String> {
    let image = root
        .get("textures")
        .and_then(Value::as_array)?
        .get(texture)?
        .get("source")
        .and_then(Value::as_usize)?;
    let def = root.get("images").and_then(Value::as_array)?.get(image)?;
    def.get("uri")
        .and_then(Value::as_str)
        .or_else(|| def.get("name").and_then(Value::as_str))
        .map(str::to_string)
}

fn parse_primitive(
    root: &Value,
    buffers: &[Vec<u8>],
    primitive: &Value,
    name: String,
    options: &ImportOptions,
) -> ImportResult<Mesh> {
    let attributes = primitive
        .get("attributes")
        .ok_or_else(|| ImportError::Parse(format!("glTF primitive '{name}': no attributes")))?;
    let position_accessor = attributes
        .get("POSITION")
        .and_then(Value::as_usize)
        .ok_or_else(|| {
            ImportError::Parse(format!("glTF primitive '{name}': no POSITION attribute"))
        })?;
    let positions = read_vec3(root, buffers, position_accessor)?;
    let count = positions.len();

    let normals_in = match attributes.get("NORMAL").and_then(Value::as_usize) {
        Some(accessor) => read_vec3(root, buffers, accessor)?,
        None => Vec::new(),
    };
    let uvs = match attributes.get("TEXCOORD_0").and_then(Value::as_usize) {
        Some(accessor) => read_vec2(root, buffers, accessor)?,
        None => Vec::new(),
    };

    let raw_indices: Vec<u32> = match primitive.get("indices").and_then(Value::as_usize) {
        Some(accessor) => read_scalars(root, buffers, accessor)?
            .into_iter()
            .map(|v| v as u32)
            .collect(),
        None => (0..count as u32).collect(),
    };

    // Primitive mode: 4 triangles (default), 5 strip, 6 fan.
    let mode = primitive.get("mode").and_then(Value::as_usize).unwrap_or(4);
    let indices = match mode {
        4 => raw_indices,
        5 => {
            let mut out = Vec::new();
            for i in 2..raw_indices.len() {
                if i % 2 == 0 {
                    out.extend([raw_indices[i - 2], raw_indices[i - 1], raw_indices[i]]);
                } else {
                    out.extend([raw_indices[i - 1], raw_indices[i - 2], raw_indices[i]]);
                }
            }
            out
        }
        6 => {
            let mut out = Vec::new();
            for i in 2..raw_indices.len() {
                out.extend([raw_indices[0], raw_indices[i - 1], raw_indices[i]]);
            }
            out
        }
        other => {
            return Err(ImportError::Unsupported(format!(
                "glTF primitive '{name}': mode {other} (only triangles/strip/fan)"
            )))
        }
    };

    let mut mesh = Mesh {
        name,
        positions,
        normals: normals_in,
        uvs,
        indices,
        material: primitive.get("material").and_then(Value::as_usize),
    };
    if mesh.normals.is_empty() && options.generate_normals {
        normals::generate_smooth_normals(&mut mesh);
    }
    if options.flip_uv_v {
        normals::flip_uv_v(&mut mesh);
    }
    Ok(mesh)
}

/// Read an accessor as flat f32 components plus the component count per element.
fn read_accessor(
    root: &Value,
    buffers: &[Vec<u8>],
    accessor_index: usize,
) -> ImportResult<(Vec<f32>, usize)> {
    let accessor = root
        .get("accessors")
        .and_then(Value::as_array)
        .and_then(|a| a.get(accessor_index))
        .ok_or_else(|| ImportError::Parse(format!("glTF accessor {accessor_index} missing")))?;
    if accessor.get("sparse").is_some() {
        return Err(ImportError::Unsupported(format!(
            "glTF accessor {accessor_index}: sparse accessors not supported"
        )));
    }
    let component_type = accessor
        .get("componentType")
        .and_then(Value::as_usize)
        .ok_or_else(|| ImportError::Parse(format!("glTF accessor {accessor_index}: no componentType")))?;
    let components = match accessor.get("type").and_then(Value::as_str) {
        Some("SCALAR") => 1,
        Some("VEC2") => 2,
        Some("VEC3") => 3,
        Some("VEC4") => 4,
        other => {
            return Err(ImportError::Unsupported(format!(
                "glTF accessor {accessor_index}: type {other:?}"
            )))
        }
    };
    let count = accessor
        .get("count")
        .and_then(Value::as_usize)
        .ok_or_else(|| ImportError::Parse(format!("glTF accessor {accessor_index}: no count")))?;
    let normalized = matches!(accessor.get("normalized"), Some(Value::Bool(true)));
    let accessor_offset = accessor
        .get("byteOffset")
        .and_then(Value::as_usize)
        .unwrap_or(0);

    let Some(view_index) = accessor.get("bufferView").and_then(Value::as_usize) else {
        // Accessor without a buffer view is all zeros per spec.
        return Ok((vec![0.0; components * count], components));
    };
    let view = root
        .get("bufferViews")
        .and_then(Value::as_array)
        .and_then(|v| v.get(view_index))
        .ok_or_else(|| ImportError::Parse(format!("glTF bufferView {view_index} missing")))?;
    let buffer_index = view
        .get("buffer")
        .and_then(Value::as_usize)
        .ok_or_else(|| ImportError::Parse(format!("glTF bufferView {view_index}: no buffer")))?;
    let buffer = buffers.get(buffer_index).ok_or_else(|| {
        ImportError::Parse(format!("glTF buffer {buffer_index} missing"))
    })?;
    let view_offset = view.get("byteOffset").and_then(Value::as_usize).unwrap_or(0);
    let component_size = component_size(component_type)?;
    let element_size = component_size * components;
    let stride = view
        .get("byteStride")
        .and_then(Value::as_usize)
        .unwrap_or(element_size);
    if stride < element_size {
        return Err(ImportError::Parse(format!(
            "glTF bufferView {view_index}: stride {stride} smaller than element {element_size}"
        )));
    }

    let mut flat = Vec::with_capacity(count * components);
    for i in 0..count {
        let base = view_offset + accessor_offset + i * stride;
        for c in 0..components {
            let at = base + c * component_size;
            let raw = buffer.get(at..at + component_size).ok_or_else(|| {
                ImportError::Parse(format!(
                    "glTF accessor {accessor_index}: data overruns buffer"
                ))
            })?;
            flat.push(read_component(raw, component_type, normalized));
        }
    }
    Ok((flat, components))
}

fn component_size(component_type: usize) -> ImportResult<usize> {
    match component_type {
        5120 | 5121 => Ok(1), // BYTE, UNSIGNED_BYTE
        5122 | 5123 => Ok(2), // SHORT, UNSIGNED_SHORT
        5125 | 5126 => Ok(4), // UNSIGNED_INT, FLOAT
        other => Err(ImportError::Unsupported(format!(
            "glTF componentType {other}"
        ))),
    }
}

fn read_component(raw: &[u8], component_type: usize, normalized: bool) -> f32 {
    match component_type {
        5120 => {
            let v = raw[0] as i8 as f32;
            if normalized { (v / 127.0).max(-1.0) } else { v }
        }
        5121 => {
            let v = raw[0] as f32;
            if normalized { v / 255.0 } else { v }
        }
        5122 => {
            let v = i16::from_le_bytes([raw[0], raw[1]]) as f32;
            if normalized { (v / 32767.0).max(-1.0) } else { v }
        }
        5123 => {
            let v = u16::from_le_bytes([raw[0], raw[1]]) as f32;
            if normalized { v / 65535.0 } else { v }
        }
        5125 => u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]) as f32,
        5126 => f32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]),
        _ => 0.0,
    }
}

fn read_vec3(root: &Value, buffers: &[Vec<u8>], accessor: usize) -> ImportResult<Vec<[f32; 3]>> {
    let (flat, components) = read_accessor(root, buffers, accessor)?;
    if components != 3 {
        return Err(ImportError::Parse(format!(
            "glTF accessor {accessor}: expected VEC3, got {components} components"
        )));
    }
    Ok(flat.chunks_exact(3).map(|r| [r[0], r[1], r[2]]).collect())
}

fn read_vec2(root: &Value, buffers: &[Vec<u8>], accessor: usize) -> ImportResult<Vec<[f32; 2]>> {
    let (flat, components) = read_accessor(root, buffers, accessor)?;
    if components != 2 {
        return Err(ImportError::Parse(format!(
            "glTF accessor {accessor}: expected VEC2, got {components} components"
        )));
    }
    Ok(flat.chunks_exact(2).map(|r| [r[0], r[1]]).collect())
}

fn read_scalars(root: &Value, buffers: &[Vec<u8>], accessor: usize) -> ImportResult<Vec<f32>> {
    let (flat, components) = read_accessor(root, buffers, accessor)?;
    if components != 1 {
        return Err(ImportError::Parse(format!(
            "glTF accessor {accessor}: expected SCALAR, got {components} components"
        )));
    }
    Ok(flat)
}

/// Node transform: explicit column-major matrix, or compose TRS.
fn node_transform(node: &Value) -> [f32; 16] {
    if let Some(matrix) = node.get("matrix").and_then(Value::as_array) {
        if matrix.len() == 16 {
            let mut out = [0.0f32; 16];
            for (slot, value) in out.iter_mut().zip(matrix) {
                *slot = value.as_f64().unwrap_or(0.0) as f32;
            }
            return out;
        }
    }
    let t = vec_of(node.get("translation"), [0.0, 0.0, 0.0]);
    let r = vec4_of(node.get("rotation"), [0.0, 0.0, 0.0, 1.0]); // xyzw
    let s = vec_of(node.get("scale"), [1.0, 1.0, 1.0]);
    let (x, y, z, w) = (r[0], r[1], r[2], r[3]);
    // Rotation matrix columns, scaled per axis, then translation.
    [
        (1.0 - 2.0 * (y * y + z * z)) * s[0],
        2.0 * (x * y + z * w) * s[0],
        2.0 * (x * z - y * w) * s[0],
        0.0,
        2.0 * (x * y - z * w) * s[1],
        (1.0 - 2.0 * (x * x + z * z)) * s[1],
        2.0 * (y * z + x * w) * s[1],
        0.0,
        2.0 * (x * z + y * w) * s[2],
        2.0 * (y * z - x * w) * s[2],
        (1.0 - 2.0 * (x * x + y * y)) * s[2],
        0.0,
        t[0],
        t[1],
        t[2],
        1.0,
    ]
}

fn vec_of(value: Option<&Value>, default: [f32; 3]) -> [f32; 3] {
    let mut out = default;
    if let Some(items) = value.and_then(Value::as_array) {
        for (slot, item) in out.iter_mut().zip(items) {
            *slot = item.as_f64().unwrap_or(*slot as f64) as f32;
        }
    }
    out
}

fn vec4_of(value: Option<&Value>, default: [f32; 4]) -> [f32; 4] {
    let mut out = default;
    if let Some(items) = value.and_then(Value::as_array) {
        for (slot, item) in out.iter_mut().zip(items) {
            *slot = item.as_f64().unwrap_or(*slot as f64) as f32;
        }
    }
    out
}
