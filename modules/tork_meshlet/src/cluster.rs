//! Meshlet building on top of meshoptimizer (MIT, via the `meshopt`
//! crate, MIT OR Apache-2.0). Validation happens here so bad input
//! is an error, never undefined behaviour in the FFI layer.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub center: [f32; 3],
    pub radius: f32,
    pub cone_apex: [f32; 3],
    pub cone_axis: [f32; 3],
    /// Reject as backfacing when the meshoptimizer cone test passes;
    /// `>= 1.0` effectively disables cone culling for this meshlet.
    pub cone_cutoff: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshletDesc {
    pub vertex_offset: u32,
    pub vertex_count: u32,
    pub triangle_offset: u32,
    pub triangle_count: u32,
    pub bounds: Bounds,
}

#[derive(Clone, Debug, Default)]
pub struct MeshletSet {
    /// Global vertex indices, grouped per meshlet.
    pub vertices: Vec<u32>,
    /// Local (u8) triangle indices into each meshlet's vertex list.
    pub triangles: Vec<u8>,
    pub meshlets: Vec<MeshletDesc>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildError {
    EmptyIndices,
    IndicesNotMultipleOf3,
    IndexOutOfRange,
    NonFinitePosition,
    BadLimits,
}

#[derive(Clone, Copy, Debug)]
pub struct BuildOptions {
    pub max_vertices: usize,
    pub max_triangles: usize,
    /// 0 = ignore cones, up to 1 = favour cone-culling efficiency.
    pub cone_weight: f32,
}

impl Default for BuildOptions {
    fn default() -> Self {
        // meshoptimizer's documented typical limits.
        Self { max_vertices: 64, max_triangles: 124, cone_weight: 0.5 }
    }
}

pub fn build_meshlets(
    indices: &[u32],
    positions: &[[f32; 3]],
    opts: BuildOptions,
) -> Result<MeshletSet, BuildError> {
    if indices.is_empty() || positions.is_empty() {
        return Err(BuildError::EmptyIndices);
    }
    if indices.len() % 3 != 0 {
        return Err(BuildError::IndicesNotMultipleOf3);
    }
    if opts.max_vertices == 0
        || opts.max_vertices > 255
        || opts.max_triangles == 0
        || opts.max_triangles > 512
        || opts.max_triangles % 4 != 0
        || !opts.cone_weight.is_finite()
    {
        return Err(BuildError::BadLimits);
    }
    if indices.iter().any(|&i| i as usize >= positions.len()) {
        return Err(BuildError::IndexOutOfRange);
    }
    if positions.iter().flatten().any(|v| !v.is_finite()) {
        return Err(BuildError::NonFinitePosition);
    }
    let bytes: Vec<u8> = positions
        .iter()
        .flat_map(|p| p.iter().flat_map(|v| v.to_ne_bytes()))
        .collect();
    let adapter = meshopt::VertexDataAdapter::new(&bytes, 12, 0)
        .map_err(|_| BuildError::BadLimits)?;
    let built = meshopt::build_meshlets(
        indices,
        &adapter,
        opts.max_vertices,
        opts.max_triangles,
        opts.cone_weight.clamp(0.0, 1.0),
    );
    let mut meshlets = Vec::with_capacity(built.len());
    for (i, m) in built.meshlets.iter().enumerate() {
        let b = meshopt::compute_meshlet_bounds(built.get(i), &adapter);
        meshlets.push(MeshletDesc {
            vertex_offset: m.vertex_offset,
            vertex_count: m.vertex_count,
            triangle_offset: m.triangle_offset,
            triangle_count: m.triangle_count,
            bounds: Bounds {
                center: b.center,
                radius: b.radius,
                cone_apex: b.cone_apex,
                cone_axis: b.cone_axis,
                cone_cutoff: b.cone_cutoff,
            },
        });
    }
    Ok(MeshletSet { vertices: built.vertices, triangles: built.triangles, meshlets })
}

impl MeshletSet {
    pub fn triangle_count(&self) -> usize {
        self.meshlets.iter().map(|m| m.triangle_count as usize).sum()
    }

    /// Global-index triangle list, meshlets contiguous. This is the
    /// buffer an indirect indexed draw consumes; `first_index` for
    /// meshlet `i` is the running triangle offset * 3.
    pub fn expand_indices(&self) -> Vec<u32> {
        let mut out = Vec::with_capacity(self.triangle_count() * 3);
        for m in &self.meshlets {
            let verts = &self.vertices
                [m.vertex_offset as usize..(m.vertex_offset + m.vertex_count) as usize];
            let tris = &self.triangles[m.triangle_offset as usize
                ..m.triangle_offset as usize + m.triangle_count as usize * 3];
            out.extend(tris.iter().map(|&t| verts[t as usize]));
        }
        out
    }
}
