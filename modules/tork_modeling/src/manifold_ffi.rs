//! Exact CSG via the upstream Manifold library
//! (elalish/manifold v4.0.0, Apache-2.0, verified at the pin
//! 2026-12-26), behind the `manifold-ffi` feature.
//!
//! The crate's own SDF core stays the always-available backend;
//! this module is the exact, guaranteed-manifold boolean path
//! for editor CSG when the SDK built from the pinned source is
//! linked (see README / `.github/workflows/native-manifold.yml`).
//! Without the feature every entry point returns
//! [`ManifoldError::Queued`] — no silent fallback to the SDF
//! approximation, because exactness is the whole point of
//! asking for Manifold.

use crate::math::Vec3;
use crate::mesh::Mesh;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManifoldError {
    /// Feature off: SDK not linked.
    Queued,
    /// Upstream reported an error status (see manifold_status).
    Status(i32),
    /// Null/empty result from upstream.
    Empty,
}

impl std::fmt::Display for ManifoldError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Queued => write!(f, "manifold-ffi feature not enabled"),
            Self::Status(c) => write!(f, "manifold status {c}"),
            Self::Empty => write!(f, "manifold returned empty result"),
        }
    }
}
impl std::error::Error for ManifoldError {}

pub type Result<T> = std::result::Result<T, ManifoldError>;

/// Whether the native SDK is linked in this build.
pub const fn available() -> bool {
    cfg!(feature = "manifold-ffi")
}

#[cfg(feature = "manifold-ffi")]
mod native {
    use std::ffi::{c_double, c_int, c_void};

    pub enum ManifoldManifold {}
    pub enum ManifoldMeshGl {}

    extern "C" {
        pub fn manifold_cube(
            x: c_double,
            y: c_double,
            z: c_double,
            center: c_int,
        ) -> *mut ManifoldManifold;
        pub fn manifold_sphere(
            radius: c_double,
            quality: *const c_void,
        ) -> *mut ManifoldManifold;
        pub fn manifold_translate(
            m: *const ManifoldManifold,
            x: c_double,
            y: c_double,
            z: c_double,
        ) -> *mut ManifoldManifold;
        pub fn manifold_union(
            a: *const ManifoldManifold,
            b: *const ManifoldManifold,
        ) -> *mut ManifoldManifold;
        pub fn manifold_difference(
            a: *const ManifoldManifold,
            b: *const ManifoldManifold,
        ) -> *mut ManifoldManifold;
        pub fn manifold_intersection(
            a: *const ManifoldManifold,
            b: *const ManifoldManifold,
        ) -> *mut ManifoldManifold;
        pub fn manifold_volume(m: *const ManifoldManifold) -> c_double;
        pub fn manifold_status(m: *const ManifoldManifold) -> c_int;
        pub fn manifold_is_empty(m: *const ManifoldManifold) -> c_int;
        pub fn manifold_get_meshgl(m: *const ManifoldManifold) -> *mut ManifoldMeshGl;
        pub fn manifold_of_meshgl(mesh: *const ManifoldMeshGl) -> *mut ManifoldManifold;
        pub fn manifold_meshgl(
            vert_props: *const f32,
            n_verts: usize,
            n_props: usize,
            tri_verts: *const u32,
            n_tris: usize,
        ) -> *mut ManifoldMeshGl;
        pub fn manifold_meshgl_num_vert(m: *const ManifoldMeshGl) -> usize;
        pub fn manifold_meshgl_num_prop(m: *const ManifoldMeshGl) -> usize;
        pub fn manifold_meshgl_vert_properties(m: *const ManifoldMeshGl) -> *const f32;
        pub fn manifold_meshgl_tri_verts(m: *const ManifoldMeshGl) -> *const u32;
        pub fn manifold_meshgl_tri_length(m: *const ManifoldMeshGl) -> usize;
        pub fn manifold_delete_manifold(m: *mut ManifoldManifold);
        pub fn manifold_delete_meshgl(m: *mut ManifoldMeshGl);
        pub fn manifold_error_string(error: c_int) -> *const std::ffi::c_char;
        // Keep c_void referenced for future opaque types.
        #[allow(dead_code)]
        pub fn manifold_delete_box(b: *mut c_void);
    }
}

/// One exact solid. Owns the upstream object; freed on drop.
pub struct Solid {
    #[cfg(feature = "manifold-ffi")]
    ptr: *mut native::ManifoldManifold,
    #[cfg(not(feature = "manifold-ffi"))]
    _private: (),
}

#[cfg(feature = "manifold-ffi")]
impl Drop for Solid {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { native::manifold_delete_manifold(self.ptr) };
        }
    }
}

impl Solid {
    #[cfg(feature = "manifold-ffi")]
    fn wrap(ptr: *mut native::ManifoldManifold) -> Result<Self> {
        if ptr.is_null() {
            return Err(ManifoldError::Empty);
        }
        let status = unsafe { native::manifold_status(ptr) };
        if status != 0 {
            unsafe { native::manifold_delete_manifold(ptr) };
            return Err(ManifoldError::Status(status));
        }
        Ok(Self { ptr })
    }

    /// Axis-aligned box of the given full size, centred.
    pub fn cube(size: Vec3) -> Result<Self> {
        #[cfg(feature = "manifold-ffi")]
        {
            Self::wrap(unsafe {
                native::manifold_cube(
                    size[0] as f64,
                    size[1] as f64,
                    size[2] as f64,
                    1,
                )
            })
        }
        #[cfg(not(feature = "manifold-ffi"))]
        {
            let _ = size;
            Err(ManifoldError::Queued)
        }
    }

    /// Sphere with upstream default circular quality.
    pub fn sphere(radius: f32) -> Result<Self> {
        #[cfg(feature = "manifold-ffi")]
        {
            Self::wrap(unsafe {
                native::manifold_sphere(radius as f64, std::ptr::null())
            })
        }
        #[cfg(not(feature = "manifold-ffi"))]
        {
            let _ = radius;
            Err(ManifoldError::Queued)
        }
    }

    /// Build from an existing closed [`Mesh`] (positions only;
    /// normals are recomputed on export).
    pub fn from_mesh(mesh: &Mesh) -> Result<Self> {
        #[cfg(feature = "manifold-ffi")]
        {
            let mut props: Vec<f32> = Vec::with_capacity(mesh.positions.len() * 3);
            for p in &mesh.positions {
                props.extend_from_slice(p);
            }
            let gl = unsafe {
                native::manifold_meshgl(
                    props.as_ptr(),
                    mesh.positions.len(),
                    3,
                    mesh.indices.as_ptr(),
                    mesh.triangle_count(),
                )
            };
            if gl.is_null() {
                return Err(ManifoldError::Empty);
            }
            let solid = Self::wrap(unsafe { native::manifold_of_meshgl(gl) });
            unsafe { native::manifold_delete_meshgl(gl) };
            solid
        }
        #[cfg(not(feature = "manifold-ffi"))]
        {
            let _ = mesh;
            Err(ManifoldError::Queued)
        }
    }

    pub fn translate(&self, offset: Vec3) -> Result<Self> {
        #[cfg(feature = "manifold-ffi")]
        {
            Self::wrap(unsafe {
                native::manifold_translate(
                    self.ptr,
                    offset[0] as f64,
                    offset[1] as f64,
                    offset[2] as f64,
                )
            })
        }
        #[cfg(not(feature = "manifold-ffi"))]
        {
            let _ = offset;
            Err(ManifoldError::Queued)
        }
    }

    pub fn union(&self, other: &Self) -> Result<Self> {
        #[cfg(feature = "manifold-ffi")]
        {
            Self::wrap(unsafe { native::manifold_union(self.ptr, other.ptr) })
        }
        #[cfg(not(feature = "manifold-ffi"))]
        {
            let _ = other;
            Err(ManifoldError::Queued)
        }
    }

    pub fn difference(&self, other: &Self) -> Result<Self> {
        #[cfg(feature = "manifold-ffi")]
        {
            Self::wrap(unsafe { native::manifold_difference(self.ptr, other.ptr) })
        }
        #[cfg(not(feature = "manifold-ffi"))]
        {
            let _ = other;
            Err(ManifoldError::Queued)
        }
    }

    pub fn intersection(&self, other: &Self) -> Result<Self> {
        #[cfg(feature = "manifold-ffi")]
        {
            Self::wrap(unsafe { native::manifold_intersection(self.ptr, other.ptr) })
        }
        #[cfg(not(feature = "manifold-ffi"))]
        {
            let _ = other;
            Err(ManifoldError::Queued)
        }
    }

    pub fn volume(&self) -> f64 {
        #[cfg(feature = "manifold-ffi")]
        {
            unsafe { native::manifold_volume(self.ptr) }
        }
        #[cfg(not(feature = "manifold-ffi"))]
        {
            0.0
        }
    }

    pub fn is_empty(&self) -> bool {
        #[cfg(feature = "manifold-ffi")]
        {
            unsafe { native::manifold_is_empty(self.ptr) != 0 }
        }
        #[cfg(not(feature = "manifold-ffi"))]
        {
            true
        }
    }

    /// Export as an indexed [`Mesh`] with recomputed normals.
    pub fn to_mesh(&self) -> Result<Mesh> {
        #[cfg(feature = "manifold-ffi")]
        {
            let gl = unsafe { native::manifold_get_meshgl(self.ptr) };
            if gl.is_null() {
                return Err(ManifoldError::Empty);
            }
            let result = (|| {
                let n_vert = unsafe { native::manifold_meshgl_num_vert(gl) };
                let n_prop = unsafe { native::manifold_meshgl_num_prop(gl) };
                let tri_len = unsafe { native::manifold_meshgl_tri_length(gl) };
                if n_vert == 0 || n_prop < 3 || tri_len % 3 != 0 {
                    return Err(ManifoldError::Empty);
                }
                let props = unsafe {
                    std::slice::from_raw_parts(
                        native::manifold_meshgl_vert_properties(gl),
                        n_vert * n_prop,
                    )
                };
                let tris = unsafe {
                    std::slice::from_raw_parts(
                        native::manifold_meshgl_tri_verts(gl),
                        tri_len,
                    )
                };
                let mut mesh = Mesh::new();
                for i in 0..n_vert {
                    let p = &props[i * n_prop..i * n_prop + 3];
                    mesh.positions.push([p[0], p[1], p[2]]);
                    mesh.normals.push([0.0, 1.0, 0.0]);
                }
                mesh.indices.extend_from_slice(tris);
                mesh.recompute_normals();
                Ok(mesh)
            })();
            unsafe { native::manifold_delete_meshgl(gl) };
            result
        }
        #[cfg(not(feature = "manifold-ffi"))]
        {
            Err(ManifoldError::Queued)
        }
    }
}

/// Upstream error text for a status code (feature on only).
pub fn error_string(status: i32) -> Option<String> {
    #[cfg(feature = "manifold-ffi")]
    {
        let p = unsafe { native::manifold_error_string(status) };
        if p.is_null() {
            None
        } else {
            Some(
                unsafe { std::ffi::CStr::from_ptr(p) }
                    .to_string_lossy()
                    .into_owned(),
            )
        }
    }
    #[cfg(not(feature = "manifold-ffi"))]
    {
        let _ = status;
        None
    }
}
