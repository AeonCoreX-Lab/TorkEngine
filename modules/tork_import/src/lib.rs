//! tork_import — asset import pipeline core for TorkEngine.
//!
//! One cooked [`Scene`] representation (meshes with positions,
//! normals, UVs, triangle indices and material assignment; PBR-ish
//! materials; node graph) produced by three backends:
//!
//! * **Native OBJ** (+MTL) — pure Rust, always available.
//! * **Native glTF 2.0 / GLB** — pure Rust, always available.
//! * **Assimp FFI** (feature `assimp`) — the Assimp C library
//!   (BSD-3-Clause, pinned v6.0.6) for the long tail of formats
//!   (FBX, Collada, STL, PLY, ...). See the crate README for the
//!   licence verdict and build instructions.
//!
//! [`import_path`] dispatches by extension: OBJ/glTF/GLB go to the
//! native core; anything else goes to Assimp when the feature is
//! enabled, and is an honest `Unsupported` error when it is not.

mod base64;
mod gltf;
mod json;
mod normals;
mod obj;
mod scene;

#[cfg(feature = "assimp")]
mod assimp_ffi;

pub use gltf::{import_glb_bytes, import_gltf_str};
pub use obj::import_obj_str;
pub use scene::{
    ImportError, ImportOptions, ImportResult, Material, Mesh, Node, Scene, IDENTITY,
};

#[cfg(feature = "assimp")]
pub use assimp_ffi::import_assimp_path;

use std::path::Path;

/// Import a model file, dispatching on its extension.
pub fn import_path(path: &Path, options: &ImportOptions) -> ImportResult<Scene> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "obj" => {
            let text = read_text(path)?;
            import_obj_str(&text, path.parent(), options)
        }
        "gltf" => {
            let text = read_text(path)?;
            import_gltf_str(&text, path.parent(), options)
        }
        "glb" => {
            let bytes = std::fs::read(path)
                .map_err(|e| ImportError::Io(format!("{}: {e}", path.display())))?;
            import_glb_bytes(&bytes, options)
        }
        _ => import_fallback(path, &ext, options),
    }
}

#[cfg(feature = "assimp")]
fn import_fallback(path: &Path, _ext: &str, options: &ImportOptions) -> ImportResult<Scene> {
    import_assimp_path(path, options)
}

#[cfg(not(feature = "assimp"))]
fn import_fallback(_path: &Path, ext: &str, _options: &ImportOptions) -> ImportResult<Scene> {
    Err(ImportError::Unsupported(format!(
        "format '.{ext}' needs the Assimp backend (build tork_import with --features assimp); \
         native core covers .obj, .gltf and .glb"
    )))
}

fn read_text(path: &Path) -> ImportResult<String> {
    std::fs::read_to_string(path)
        .map_err(|e| ImportError::Io(format!("{}: {e}", path.display())))
}
