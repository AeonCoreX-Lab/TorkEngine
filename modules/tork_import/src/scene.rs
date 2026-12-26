//! Imported scene types shared by every backend (native OBJ, native
//! glTF/GLB, Assimp FFI). One cooked representation, so downstream
//! engine code never cares which importer produced a mesh.

use std::fmt;

/// A triangle mesh. `indices` is always a triangle list (polygons,
/// strips and fans are converted at import). `normals` is either empty
/// (only when generation was disabled and the source had none) or the
/// same length as `positions`; same rule for `uvs`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub name: String,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    /// Index into `Scene::materials`, if the source assigned one.
    pub material: Option<usize>,
}

impl Mesh {
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    /// Axis-aligned bounds as `(min, max)`, or `None` for an empty mesh.
    pub fn bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        let first = *self.positions.first()?;
        let (mut lo, mut hi) = (first, first);
        for p in &self.positions[1..] {
            for a in 0..3 {
                lo[a] = lo[a].min(p[a]);
                hi[a] = hi[a].max(p[a]);
            }
        }
        Some((lo, hi))
    }

    /// Structural sanity: attribute lengths and index range.
    pub fn validate(&self) -> Result<(), ImportError> {
        let n = self.positions.len();
        if !self.normals.is_empty() && self.normals.len() != n {
            return Err(ImportError::Invalid(format!(
                "mesh '{}': {} normals for {n} positions",
                self.name,
                self.normals.len()
            )));
        }
        if !self.uvs.is_empty() && self.uvs.len() != n {
            return Err(ImportError::Invalid(format!(
                "mesh '{}': {} uvs for {n} positions",
                self.name,
                self.uvs.len()
            )));
        }
        if self.indices.len() % 3 != 0 {
            return Err(ImportError::Invalid(format!(
                "mesh '{}': index count {} is not a multiple of 3",
                self.name,
                self.indices.len()
            )));
        }
        if let Some(&bad) = self.indices.iter().find(|&&i| i as usize >= n) {
            return Err(ImportError::Invalid(format!(
                "mesh '{}': index {bad} out of range ({n} vertices)",
                self.name
            )));
        }
        Ok(())
    }
}

/// PBR-ish material. OBJ/MTL Phong values are mapped onto this
/// (diffuse -> base colour, shininess -> roughness approximation);
/// glTF and Assimp PBR values map directly.
#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    pub name: String,
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    /// Texture reference as written in the source (file name / URI /
    /// image name). Decoding textures is the asset cooker's job.
    pub base_color_texture: Option<String>,
}

impl Default for Material {
    fn default() -> Self {
        Material {
            name: String::new(),
            base_color: [1.0, 1.0, 1.0, 1.0],
            metallic: 0.0,
            roughness: 1.0,
            base_color_texture: None,
        }
    }
}

/// Scene-graph node. `transform` is column-major (glTF convention);
/// the Assimp backend transposes its row-major matrices into this.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub name: String,
    /// Indices into `Scene::meshes` attached to this node.
    pub meshes: Vec<usize>,
    pub transform: [f32; 16],
    /// Indices into `Scene::nodes`.
    pub children: Vec<usize>,
}

impl Default for Node {
    fn default() -> Self {
        Node {
            name: String::new(),
            meshes: Vec::new(),
            transform: IDENTITY,
            children: Vec::new(),
        }
    }
}

pub const IDENTITY: [f32; 16] = [
    1.0, 0.0, 0.0, 0.0, //
    0.0, 1.0, 0.0, 0.0, //
    0.0, 0.0, 1.0, 0.0, //
    0.0, 0.0, 0.0, 1.0,
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub meshes: Vec<Mesh>,
    pub materials: Vec<Material>,
    pub nodes: Vec<Node>,
    /// Which backend/format produced this scene ("obj", "gltf", "glb",
    /// "assimp:<ext>").
    pub source_format: String,
}

impl Scene {
    pub fn total_vertices(&self) -> usize {
        self.meshes.iter().map(|m| m.positions.len()).sum()
    }

    pub fn total_triangles(&self) -> usize {
        self.meshes.iter().map(Mesh::triangle_count).sum()
    }

    pub fn validate(&self) -> Result<(), ImportError> {
        for mesh in &self.meshes {
            mesh.validate()?;
            if let Some(m) = mesh.material {
                if m >= self.materials.len() {
                    return Err(ImportError::Invalid(format!(
                        "mesh '{}': material index {m} out of range",
                        mesh.name
                    )));
                }
            }
        }
        Ok(())
    }
}

/// Options shared by all backends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImportOptions {
    /// Generate smooth (area-weighted) normals when the source has
    /// none. Default: true.
    pub generate_normals: bool,
    /// Flip the V texture coordinate (`v -> 1 - v`). Default: false;
    /// sources are kept as authored.
    pub flip_uv_v: bool,
}

impl Default for ImportOptions {
    fn default() -> Self {
        ImportOptions {
            generate_normals: true,
            flip_uv_v: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ImportError {
    Io(String),
    /// Malformed input, with location context where available.
    Parse(String),
    /// Well-formed input using a feature this importer does not support.
    Unsupported(String),
    /// Structurally invalid scene data.
    Invalid(String),
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ImportError::Io(m) => write!(f, "io error: {m}"),
            ImportError::Parse(m) => write!(f, "parse error: {m}"),
            ImportError::Unsupported(m) => write!(f, "unsupported: {m}"),
            ImportError::Invalid(m) => write!(f, "invalid scene: {m}"),
        }
    }
}

impl std::error::Error for ImportError {}

pub type ImportResult<T> = Result<T, ImportError>;
