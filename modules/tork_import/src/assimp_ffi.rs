//! Assimp C API backend (feature `assimp`).
//!
//! Assimp (Open Asset Import Library) is BSD-3-Clause; pinned
//! version v6.0.6 — see the crate README for the licence verdict and
//! build instructions. This module is a hand-written FFI binding to
//! the stable C API (`aiImportFile` / `aiReleaseImport` /
//! `aiGetErrorString` / `aiGetMaterial*`), with `repr(C)` layouts
//! transcribed from the v6.0.6 headers (`scene.h`, `mesh.h`,
//! `material.h`, `types.h`). Only the field prefixes this crate reads
//! are declared; Assimp allocates the structs, we never do.
//!
//! Post-processing requested from Assimp: triangulate, join identical
//! vertices, sort by primitive type, plus smooth-normal generation /
//! UV flip when the shared options ask for them. The result is
//! converted into the same `Scene` type the native backends produce.
//! Skins, animations, cameras and lights are not surfaced yet.

#![allow(non_snake_case)]

use std::ffi::{c_char, c_float, c_int, c_uint, CString};
use std::path::Path;

use crate::scene::{ImportError, ImportOptions, ImportResult, Material, Mesh, Node, Scene};

// aiPostProcessSteps (postprocess.h, v6.0.6).
const AI_PROCESS_CALC_TANGENT_SPACE: c_uint = 0x1;
const AI_PROCESS_JOIN_IDENTICAL_VERTICES: c_uint = 0x2;
const AI_PROCESS_TRIANGULATE: c_uint = 0x8;
const AI_PROCESS_GEN_SMOOTH_NORMALS: c_uint = 0x40;
const AI_PROCESS_SORT_BY_P_TYPE: c_uint = 0x8000;
const AI_PROCESS_FLIP_UVS: c_uint = 0x800000;

const AI_MAX_NUMBER_OF_COLOR_SETS: usize = 8;
const AI_MAX_NUMBER_OF_TEXTURECOORDS: usize = 8;
const AI_MAXLEN: usize = 1024;

#[repr(C)]
#[derive(Clone, Copy)]
struct AiVector3D {
    x: c_float,
    y: c_float,
    z: c_float,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct AiColor4D {
    r: c_float,
    g: c_float,
    b: c_float,
    a: c_float,
}

#[repr(C)]
struct AiString {
    length: u32,
    data: [c_char; AI_MAXLEN],
}

impl AiString {
    fn empty() -> Self {
        AiString {
            length: 0,
            data: [0; AI_MAXLEN],
        }
    }

    fn to_string(&self) -> String {
        let len = (self.length as usize).min(AI_MAXLEN - 1);
        let bytes: Vec<u8> = self.data[..len].iter().map(|&c| c as u8).collect();
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

#[repr(C)]
struct AiFace {
    mNumIndices: c_uint,
    mIndices: *mut c_uint,
}

/// Field prefix of `aiMesh` up to `mName` (mesh.h). Later fields
/// (bones, anim meshes, AABB, ...) are not read.
#[repr(C)]
struct AiMesh {
    mPrimitiveTypes: c_uint,
    mNumVertices: c_uint,
    mNumFaces: c_uint,
    mVertices: *mut AiVector3D,
    mNormals: *mut AiVector3D,
    mTangents: *mut AiVector3D,
    mBitangents: *mut AiVector3D,
    mColors: [*mut AiColor4D; AI_MAX_NUMBER_OF_COLOR_SETS],
    mTextureCoords: [*mut AiVector3D; AI_MAX_NUMBER_OF_TEXTURECOORDS],
    mNumUVComponents: [c_uint; AI_MAX_NUMBER_OF_TEXTURECOORDS],
    mFaces: *mut AiFace,
    mNumBones: c_uint,
    mBones: *mut *mut std::ffi::c_void,
    mMaterialIndex: c_uint,
    mName: AiString,
}

/// Field prefix of `aiNode` (scene.h). `mTransformation` is
/// row-major in Assimp; converted to column-major on copy.
#[repr(C)]
struct AiNode {
    mName: AiString,
    mTransformation: [c_float; 16],
    mParent: *mut AiNode,
    mNumChildren: c_uint,
    mChildren: *mut *mut AiNode,
    mNumMeshes: c_uint,
    mMeshes: *mut c_uint,
}

/// Field prefix of `aiScene` (scene.h).
#[repr(C)]
struct AiScene {
    mFlags: c_uint,
    mRootNode: *mut AiNode,
    mNumMeshes: c_uint,
    mMeshes: *mut *mut AiMesh,
    mNumMaterials: c_uint,
    mMaterials: *mut *mut std::ffi::c_void,
}

extern "C" {
    fn aiImportFile(file: *const c_char, flags: c_uint) -> *const AiScene;
    fn aiReleaseImport(scene: *const AiScene);
    fn aiGetErrorString() -> *const c_char;
    fn aiGetMaterialString(
        mat: *const std::ffi::c_void,
        key: *const c_char,
        ty: c_uint,
        index: c_uint,
        out: *mut AiString,
    ) -> c_int;
    fn aiGetMaterialColor(
        mat: *const std::ffi::c_void,
        key: *const c_char,
        ty: c_uint,
        index: c_uint,
        out: *mut AiColor4D,
    ) -> c_int;
    fn aiGetMaterialFloatArray(
        mat: *const std::ffi::c_void,
        key: *const c_char,
        ty: c_uint,
        index: c_uint,
        out: *mut c_float,
        max: *mut c_uint,
    ) -> c_int;
    fn aiGetMaterialTexture(
        mat: *const std::ffi::c_void,
        ty: c_uint,
        index: c_uint,
        path: *mut AiString,
        mapping: *mut c_uint,
        uv_index: *mut c_uint,
        blend: *mut c_float,
        op: *mut c_uint,
        map_mode: *mut c_uint,
        flags: *mut c_uint,
    ) -> c_int;
}

// aiTextureType_BASE_COLOR = 12, aiTextureType_DIFFUSE = 1 (material.h).
const AI_TEXTURE_TYPE_DIFFUSE: c_uint = 1;
const AI_TEXTURE_TYPE_BASE_COLOR: c_uint = 12;

/// Import any format Assimp understands (FBX, Collada, STL, PLY,
/// OBJ, glTF, ...) through the Assimp C library.
pub fn import_assimp_path(path: &Path, options: &ImportOptions) -> ImportResult<Scene> {
    let c_path = CString::new(path.to_string_lossy().as_bytes())
        .map_err(|_| ImportError::Io(format!("path contains NUL: {}", path.display())))?;
    let mut flags = AI_PROCESS_TRIANGULATE
        | AI_PROCESS_JOIN_IDENTICAL_VERTICES
        | AI_PROCESS_SORT_BY_P_TYPE
        | AI_PROCESS_CALC_TANGENT_SPACE;
    if options.generate_normals {
        flags |= AI_PROCESS_GEN_SMOOTH_NORMALS;
    }
    if options.flip_uv_v {
        flags |= AI_PROCESS_FLIP_UVS;
    }

    // SAFETY: c_path is NUL-terminated and outlives the call. A null
    // return is checked; the scene is released on every path below
    // after conversion (conversion copies all data out).
    let raw = unsafe { aiImportFile(c_path.as_ptr(), flags) };
    if raw.is_null() {
        let message = unsafe {
            let ptr = aiGetErrorString();
            if ptr.is_null() {
                "unknown Assimp error".to_string()
            } else {
                std::ffi::CStr::from_ptr(ptr).to_string_lossy().into_owned()
            }
        };
        return Err(ImportError::Parse(format!(
            "Assimp failed to import {}: {message}",
            path.display()
        )));
    }
    let result = unsafe { convert_scene(&*raw, path) };
    unsafe { aiReleaseImport(raw) };
    result
}

/// # Safety
/// `raw` must be a live aiScene from `aiImportFile`.
unsafe fn convert_scene(raw: &AiScene, path: &Path) -> ImportResult<Scene> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let mut scene = Scene {
        source_format: format!("assimp:{ext}"),
        ..Scene::default()
    };

    for i in 0..raw.mNumMaterials as usize {
        let mat = *raw.mMaterials.add(i);
        scene.materials.push(convert_material(mat, i));
    }
    // Node mesh references use Assimp's indices; map them to the
    // converted list (non-triangle meshes are dropped).
    let mut mesh_map: Vec<Option<usize>> = Vec::new();
    for i in 0..raw.mNumMeshes as usize {
        let mesh = &**raw.mMeshes.add(i);
        match convert_mesh(mesh, i, scene.materials.len()) {
            Some(converted) => {
                mesh_map.push(Some(scene.meshes.len()));
                scene.meshes.push(converted);
            }
            None => mesh_map.push(None),
        }
    }
    if scene.meshes.is_empty() {
        return Err(ImportError::Parse(format!(
            "Assimp imported no triangle meshes from {}",
            path.display()
        )));
    }
    if !raw.mRootNode.is_null() {
        convert_node(&*raw.mRootNode, &mesh_map, &mut scene.nodes);
    }
    scene.validate()?;
    Ok(scene)
}

/// # Safety
/// `mat` must be a live aiMaterial pointer.
unsafe fn convert_material(mat: *const std::ffi::c_void, index: usize) -> Material {
    let mut material = Material {
        name: format!("material{index}"),
        ..Material::default()
    };
    // AI_MATKEY_NAME = "?mat.name", 0, 0
    let mut name = AiString::empty();
    if aiGetMaterialString(mat, c"?mat.name".as_ptr(), 0, 0, &mut name) == 0 {
        let text = name.to_string();
        if !text.is_empty() {
            material.name = text;
        }
    }
    // AI_MATKEY_BASE_COLOR = "$clr.base", falling back to diffuse.
    let mut color = AiColor4D {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    };
    if aiGetMaterialColor(mat, c"$clr.base".as_ptr(), 0, 0, &mut color) == 0
        || aiGetMaterialColor(mat, c"$clr.diffuse".as_ptr(), 0, 0, &mut color) == 0
    {
        material.base_color = [color.r, color.g, color.b, color.a];
    }
    let mut value: c_float = 0.0;
    let mut count: c_uint = 1;
    if aiGetMaterialFloatArray(
        mat,
        c"$mat.metallicFactor".as_ptr(),
        0,
        0,
        &mut value,
        &mut count,
    ) == 0
    {
        material.metallic = value;
    }
    count = 1;
    if aiGetMaterialFloatArray(
        mat,
        c"$mat.roughnessFactor".as_ptr(),
        0,
        0,
        &mut value,
        &mut count,
    ) == 0
    {
        material.roughness = value;
    }
    for ty in [AI_TEXTURE_TYPE_BASE_COLOR, AI_TEXTURE_TYPE_DIFFUSE] {
        let mut tex_path = AiString::empty();
        let ok = aiGetMaterialTexture(
            mat,
            ty,
            0,
            &mut tex_path,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        ) == 0;
        if ok {
            let text = tex_path.to_string();
            if !text.is_empty() {
                material.base_color_texture = Some(text);
                break;
            }
        }
    }
    material
}

/// # Safety
/// `mesh` must be a live aiMesh. Returns `None` for non-triangle
/// meshes (points/lines after SortByPType).
unsafe fn convert_mesh(mesh: &AiMesh, index: usize, num_materials: usize) -> Option<Mesh> {
    let num_vertices = mesh.mNumVertices as usize;
    if num_vertices == 0 || mesh.mVertices.is_null() {
        return None;
    }
    let positions: Vec<[f32; 3]> = std::slice::from_raw_parts(mesh.mVertices, num_vertices)
        .iter()
        .map(|v| [v.x, v.y, v.z])
        .collect();
    let normals: Vec<[f32; 3]> = if mesh.mNormals.is_null() {
        Vec::new()
    } else {
        std::slice::from_raw_parts(mesh.mNormals, num_vertices)
            .iter()
            .map(|v| [v.x, v.y, v.z])
            .collect()
    };
    let uvs: Vec<[f32; 2]> = if mesh.mTextureCoords[0].is_null() {
        Vec::new()
    } else {
        std::slice::from_raw_parts(mesh.mTextureCoords[0], num_vertices)
            .iter()
            .map(|v| [v.x, v.y])
            .collect()
    };
    let mut indices = Vec::new();
    if !mesh.mFaces.is_null() {
        for face in std::slice::from_raw_parts(mesh.mFaces, mesh.mNumFaces as usize) {
            if face.mNumIndices == 3 && !face.mIndices.is_null() {
                indices.extend_from_slice(std::slice::from_raw_parts(face.mIndices, 3));
            }
        }
    }
    if indices.is_empty() {
        return None;
    }
    let name = mesh.mName.to_string();
    Some(Mesh {
        name: if name.is_empty() {
            format!("mesh{index}")
        } else {
            name
        },
        positions,
        normals,
        uvs,
        indices,
        material: {
            let m = mesh.mMaterialIndex as usize;
            (m < num_materials).then_some(m)
        },
    })
}

/// Depth-first node conversion; returns the new node's index.
///
/// # Safety
/// `node` must be a live aiNode in the scene being converted.
unsafe fn convert_node(node: &AiNode, mesh_map: &[Option<usize>], out: &mut Vec<Node>) -> usize {
    let index = out.len();
    out.push(Node::default());
    let meshes: Vec<usize> = if node.mMeshes.is_null() {
        Vec::new()
    } else {
        std::slice::from_raw_parts(node.mMeshes, node.mNumMeshes as usize)
            .iter()
            .filter_map(|&m| mesh_map.get(m as usize).copied().flatten())
            .collect()
    };
    // Assimp matrices are row-major; Scene stores column-major.
    let m = node.mTransformation;
    let mut transform = [0.0f32; 16];
    for row in 0..4 {
        for col in 0..4 {
            transform[col * 4 + row] = m[row * 4 + col];
        }
    }
    let mut children = Vec::new();
    if !node.mChildren.is_null() {
        for i in 0..node.mNumChildren as usize {
            let child = *node.mChildren.add(i);
            if !child.is_null() {
                children.push(convert_node(&*child, mesh_map, out));
            }
        }
    }
    out[index] = Node {
        name: node.mName.to_string(),
        meshes,
        transform,
        children,
    };
    index
}
