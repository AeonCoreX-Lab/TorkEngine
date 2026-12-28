//! Triangle-mesh geometry for voxelisation: exact closest-point
//! queries, pseudo-normal signed distance, and a BVH so baking a
//! mesh into bricks costs roughly `O(voxels log triangles)` instead
//! of `O(voxels * triangles)`.
//!
//! Signed distance follows the pseudo-normal method of Bærentzen &
//! Aanæs, "Signed Distance Computation Using the Angle Weighted
//! Pseudo-normal" (IEEE TVCG 11(3), 2005): the sign is decided by
//! the angle-weighted pseudo-normal at the closest feature (face,
//! edge, or vertex), which is well-defined for closed, consistently
//! wound meshes. Open or inconsistently wound meshes have no true
//! inside; [`TriangleMesh::unsigned_distance`] is the honest query
//! for those, and the voxeliser exposes it as a mode.
//!
//! Own implementation from the published method; no external code.

use crate::math::Vec3;
use std::collections::HashMap;

/// One triangle with the material the brick grid bakes per voxel.
/// Winding defines the outward face normal (counter-clockwise when
/// viewed from outside, the usual engine convention).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Triangle {
    pub positions: [Vec3; 3],
    pub albedo: Vec3,
    pub emissive: Vec3,
}

impl Triangle {
    pub fn new(positions: [Vec3; 3], albedo: Vec3, emissive: Vec3) -> Self {
        Self {
            positions,
            albedo,
            emissive,
        }
    }

    /// Unnormalised face normal; its length is twice the area.
    pub fn face_normal_raw(&self) -> Vec3 {
        cross(
            self.positions[1] - self.positions[0],
            self.positions[2] - self.positions[0],
        )
    }

    pub fn face_normal(&self) -> Vec3 {
        self.face_normal_raw().normalized()
    }

    pub fn area(&self) -> f32 {
        self.face_normal_raw().length() * 0.5
    }

    pub fn bounds(&self) -> (Vec3, Vec3) {
        let mut lo = self.positions[0];
        let mut hi = self.positions[0];
        for p in &self.positions[1..] {
            lo = component_min(lo, *p);
            hi = component_max(hi, *p);
        }
        (lo, hi)
    }

    pub fn centroid(&self) -> Vec3 {
        (self.positions[0] + self.positions[1] + self.positions[2]) * (1.0 / 3.0)
    }
}

pub fn cross(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(
        a.y * b.z - a.z * b.y,
        a.z * b.x - a.x * b.z,
        a.x * b.y - a.y * b.x,
    )
}

pub fn component_min(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(a.x.min(b.x), a.y.min(b.y), a.z.min(b.z))
}

pub fn component_max(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(a.x.max(b.x), a.y.max(b.y), a.z.max(b.z))
}

/// Why a mesh was rejected.
#[derive(Clone, Debug, PartialEq)]
pub enum MeshError {
    /// No triangles at all.
    Empty,
    /// A position or material component was NaN/infinite.
    NonFinite { triangle: usize },
    /// A triangle with (near-)zero area: it has no face normal, so
    /// neither pseudo-normal sign nor material baking is meaningful.
    Degenerate { triangle: usize, area: f32 },
    /// Indexed-mesh index out of range.
    IndexOutOfRange { index: u32, vertex_count: usize },
    /// Index count not a multiple of three.
    IndexCountNotMultipleOfThree { count: usize },
}

impl std::fmt::Display for MeshError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MeshError::Empty => write!(f, "mesh has no triangles"),
            MeshError::NonFinite { triangle } => {
                write!(f, "triangle {triangle} has a non-finite component")
            }
            MeshError::Degenerate { triangle, area } => {
                write!(f, "triangle {triangle} is degenerate (area {area})")
            }
            MeshError::IndexOutOfRange {
                index,
                vertex_count,
            } => {
                write!(f, "index {index} out of range for {vertex_count} vertices")
            }
            MeshError::IndexCountNotMultipleOfThree { count } => {
                write!(f, "index count {count} is not a multiple of three")
            }
        }
    }
}

impl std::error::Error for MeshError {}

fn finite3(v: Vec3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

/// Exact closest point on a triangle to `p`, with barycentric
/// coordinates of the closest point. Region classification after
/// Ericson, *Real-Time Collision Detection* (2005), §5.1.5.
pub fn closest_point_triangle(p: Vec3, tri: &Triangle) -> (Vec3, [f32; 3]) {
    let (a, b, c) = (tri.positions[0], tri.positions[1], tri.positions[2]);
    let ab = b - a;
    let ac = c - a;
    let ap = p - a;
    let d1 = ab.dot(ap);
    let d2 = ac.dot(ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return (a, [1.0, 0.0, 0.0]);
    }
    let bp = p - b;
    let d3 = ab.dot(bp);
    let d4 = ac.dot(bp);
    if d3 >= 0.0 && d4 <= d3 {
        return (b, [0.0, 1.0, 0.0]);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return (a + ab * v, [1.0 - v, v, 0.0]);
    }
    let cp = p - c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0.0 && d5 <= d6 {
        return (c, [0.0, 0.0, 1.0]);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return (a + ac * w, [1.0 - w, 0.0, w]);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (b + (c - b) * w, [0.0, 1.0 - w, w]);
    }
    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    (a + ab * v + ac * w, [1.0 - v - w, v, w])
}

/// Conservative triangle vs axis-aligned box overlap (separating
/// axis test, Akenine-Möller 2001): 3 box axes, the triangle plane,
/// and 9 edge×axis cross products. Used to mark surface voxels and
/// candidate bricks without missing thin geometry between voxel
/// centres.
pub fn triangle_box_overlap(tri: &Triangle, box_min: Vec3, box_max: Vec3) -> bool {
    let center = (box_min + box_max) * 0.5;
    let half = (box_max - box_min) * 0.5;
    let v = [
        tri.positions[0] - center,
        tri.positions[1] - center,
        tri.positions[2] - center,
    ];
    // Box axes: triangle AABB vs box.
    for axis in 0..3 {
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        for p in &v {
            lo = lo.min(p.to_array()[axis]);
            hi = hi.max(p.to_array()[axis]);
        }
        if lo > half.to_array()[axis] || hi < -half.to_array()[axis] {
            return false;
        }
    }
    // Triangle plane vs box.
    let normal = tri.face_normal_raw();
    let d = normal.dot(v[0]);
    let radius = half.x * normal.x.abs() + half.y * normal.y.abs() + half.z * normal.z.abs();
    if d.abs() > radius {
        return false;
    }
    // Edge × box-axis separating axes.
    let edges = [v[1] - v[0], v[2] - v[1], v[0] - v[2]];
    let axes = [
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::new(0.0, 0.0, 1.0),
    ];
    for edge in &edges {
        for axis in &axes {
            let test = cross(*axis, *edge);
            if test.length() < 1e-12 {
                continue;
            }
            let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
            for p in &v {
                let proj = test.dot(*p);
                lo = lo.min(proj);
                hi = hi.max(proj);
            }
            let r = half.x * test.x.abs() + half.y * test.y.abs() + half.z * test.z.abs();
            if lo > r || hi < -r {
                return false;
            }
        }
    }
    true
}

type VertexKey = [u32; 3];

fn vertex_key(p: Vec3) -> VertexKey {
    // Exact bit identity: indexed meshes share positions exactly,
    // and soup meshes from one exporter do too. -0.0 folds to 0.0.
    [
        (p.x + 0.0).to_bits(),
        (p.y + 0.0).to_bits(),
        (p.z + 0.0).to_bits(),
    ]
}

#[derive(Clone, Copy, Debug)]
struct BvhNode {
    min: Vec3,
    max: Vec3,
    /// Left child node index, or `u32::MAX` for a leaf.
    left: u32,
    right: u32,
    /// Leaf range into `order`.
    start: u32,
    count: u32,
}

/// Result of a closest-surface query.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClosestHit {
    pub distance: f32,
    pub point: Vec3,
    pub triangle: usize,
    pub barycentric: [f32; 3],
    /// Pseudo-normal at the closest feature (outward for closed,
    /// consistently wound meshes).
    pub pseudo_normal: Vec3,
}

/// A validated triangle mesh with pseudo-normals and a BVH.
#[derive(Clone, Debug)]
pub struct TriangleMesh {
    triangles: Vec<Triangle>,
    /// Angle-weighted vertex pseudo-normals per triangle corner.
    corner_normals: Vec<[Vec3; 3]>,
    /// Edge pseudo-normal per triangle edge (edge i runs from
    /// corner i to corner (i+1)%3): normalised sum of the face
    /// normals sharing the edge.
    edge_normals: Vec<[Vec3; 3]>,
    bounds: (Vec3, Vec3),
    nodes: Vec<BvhNode>,
    order: Vec<u32>,
}

const BVH_LEAF_SIZE: usize = 8;

impl TriangleMesh {
    /// Build from triangle soup. Degenerate/non-finite triangles are
    /// rejected rather than silently dropped: a voxelised field
    /// built on broken input would be wrong in ways that are hard
    /// to see, so the caller hears about it.
    pub fn new(triangles: Vec<Triangle>) -> Result<Self, MeshError> {
        if triangles.is_empty() {
            return Err(MeshError::Empty);
        }
        for (i, tri) in triangles.iter().enumerate() {
            if !tri.positions.iter().all(|p| finite3(*p))
                || !finite3(tri.albedo)
                || !finite3(tri.emissive)
            {
                return Err(MeshError::NonFinite { triangle: i });
            }
            let area = tri.area();
            if area <= 1e-12 {
                return Err(MeshError::Degenerate { triangle: i, area });
            }
        }

        // Angle-weighted vertex pseudo-normals (Bærentzen & Aanæs):
        // each face contributes its normal weighted by the corner
        // angle at that vertex.
        let mut vertex_accum: HashMap<VertexKey, Vec3> = HashMap::new();
        // Edge pseudo-normals: sum of adjacent face normals.
        let mut edge_accum: HashMap<(VertexKey, VertexKey), Vec3> = HashMap::new();
        for tri in &triangles {
            let n = tri.face_normal();
            for corner in 0..3 {
                let p = tri.positions[corner];
                let e1 = (tri.positions[(corner + 1) % 3] - p).normalized();
                let e2 = (tri.positions[(corner + 2) % 3] - p).normalized();
                let angle = e1.dot(e2).clamp(-1.0, 1.0).acos();
                let entry = vertex_accum.entry(vertex_key(p)).or_insert(Vec3::ZERO);
                *entry = *entry + n * angle;
                let a = vertex_key(tri.positions[corner]);
                let b = vertex_key(tri.positions[(corner + 1) % 3]);
                let key = if a <= b { (a, b) } else { (b, a) };
                let entry = edge_accum.entry(key).or_insert(Vec3::ZERO);
                *entry = *entry + n;
            }
        }
        let mut corner_normals = Vec::with_capacity(triangles.len());
        let mut edge_normals = Vec::with_capacity(triangles.len());
        for tri in &triangles {
            let face = tri.face_normal();
            let mut corners = [Vec3::ZERO; 3];
            let mut edges = [Vec3::ZERO; 3];
            for corner in 0..3 {
                let accum = vertex_accum[&vertex_key(tri.positions[corner])];
                corners[corner] = if accum.length() > 1e-12 {
                    accum.normalized()
                } else {
                    face
                };
                let a = vertex_key(tri.positions[corner]);
                let b = vertex_key(tri.positions[(corner + 1) % 3]);
                let key = if a <= b { (a, b) } else { (b, a) };
                let accum = edge_accum[&key];
                edges[corner] = if accum.length() > 1e-12 {
                    accum.normalized()
                } else {
                    face
                };
            }
            corner_normals.push(corners);
            edge_normals.push(edges);
        }

        let mut lo = triangles[0].bounds().0;
        let mut hi = triangles[0].bounds().1;
        for tri in &triangles[1..] {
            let (tlo, thi) = tri.bounds();
            lo = component_min(lo, tlo);
            hi = component_max(hi, thi);
        }

        let mut order: Vec<u32> = (0..triangles.len() as u32).collect();
        let mut nodes = Vec::new();
        build_bvh(&triangles, &mut order, 0, triangles.len(), &mut nodes);

        Ok(Self {
            triangles,
            corner_normals,
            edge_normals,
            bounds: (lo, hi),
            nodes,
            order,
        })
    }

    /// Build from an indexed mesh with one material for all faces.
    pub fn from_indexed(
        positions: &[Vec3],
        indices: &[u32],
        albedo: Vec3,
        emissive: Vec3,
    ) -> Result<Self, MeshError> {
        if indices.len() % 3 != 0 {
            return Err(MeshError::IndexCountNotMultipleOfThree {
                count: indices.len(),
            });
        }
        let mut triangles = Vec::with_capacity(indices.len() / 3);
        for chunk in indices.chunks_exact(3) {
            let mut corners = [Vec3::ZERO; 3];
            for (slot, &index) in corners.iter_mut().zip(chunk) {
                *slot = *positions
                    .get(index as usize)
                    .ok_or(MeshError::IndexOutOfRange {
                        index,
                        vertex_count: positions.len(),
                    })?;
            }
            triangles.push(Triangle::new(corners, albedo, emissive));
        }
        Self::new(triangles)
    }

    /// Axis-aligned box as 12 triangles (outward winding), the
    /// mesh analogue of an analytic box occluder — useful for
    /// rooms, floors, and tests.
    pub fn box_mesh(min: Vec3, max: Vec3, albedo: Vec3, emissive: Vec3) -> Self {
        let c = [
            Vec3::new(min.x, min.y, min.z),
            Vec3::new(max.x, min.y, min.z),
            Vec3::new(max.x, max.y, min.z),
            Vec3::new(min.x, max.y, min.z),
            Vec3::new(min.x, min.y, max.z),
            Vec3::new(max.x, min.y, max.z),
            Vec3::new(max.x, max.y, max.z),
            Vec3::new(min.x, max.y, max.z),
        ];
        // Quads wound counter-clockwise seen from outside.
        let quads = [
            [0, 3, 2, 1], // -z
            [4, 5, 6, 7], // +z
            [0, 1, 5, 4], // -y
            [3, 7, 6, 2], // +y
            [0, 4, 7, 3], // -x
            [1, 2, 6, 5], // +x
        ];
        let mut triangles = Vec::with_capacity(12);
        for q in quads {
            triangles.push(Triangle::new([c[q[0]], c[q[1]], c[q[2]]], albedo, emissive));
            triangles.push(Triangle::new([c[q[0]], c[q[2]], c[q[3]]], albedo, emissive));
        }
        Self::new(triangles).expect("box mesh is valid when min < max")
    }

    pub fn triangles(&self) -> &[Triangle] {
        &self.triangles
    }

    pub fn triangle_count(&self) -> usize {
        self.triangles.len()
    }

    pub fn bounds(&self) -> (Vec3, Vec3) {
        self.bounds
    }

    /// Angle-weighted pseudo-normals at a triangle's corners (the
    /// GPU voxeliser packs these to decide sign near vertices).
    pub fn corner_pseudo_normals(&self, triangle: usize) -> [Vec3; 3] {
        self.corner_normals[triangle]
    }

    /// BVH node count (diagnostics / memory accounting).
    pub fn bvh_nodes(&self) -> usize {
        self.nodes.len()
    }

    fn pseudo_normal(&self, triangle: usize, barycentric: [f32; 3]) -> Vec3 {
        let eps = 1e-6;
        let zeros = barycentric.iter().filter(|b| **b <= eps).count();
        match zeros {
            // Face interior.
            0 => self.triangles[triangle].face_normal(),
            // Edge opposite the zero-barycentric corner: edge index
            // is the corner the edge starts at, i.e. (zero+1)%3.
            1 => {
                let zero = barycentric.iter().position(|b| *b <= eps).unwrap();
                self.edge_normals[triangle][(zero + 1) % 3]
            }
            // Vertex.
            _ => {
                let corner = barycentric
                    .iter()
                    .enumerate()
                    .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
                    .map(|(i, _)| i)
                    .unwrap();
                self.corner_normals[triangle][corner]
            }
        }
    }

    /// Closest surface point via BVH branch-and-bound. Exact: the
    /// same answer as testing every triangle (a test asserts this
    /// against brute force).
    pub fn closest(&self, p: Vec3) -> ClosestHit {
        let mut best_sq = f32::INFINITY;
        let mut best: Option<(usize, Vec3, [f32; 3])> = None;
        // Iterative stack; BVH depth is logarithmic, 64 is ample.
        let mut stack = [0u32; 64];
        let mut depth = 0usize;
        stack[0] = 0;
        depth += 1;
        while depth > 0 {
            depth -= 1;
            let node = self.nodes[stack[depth] as usize];
            if aabb_distance_sq(p, node.min, node.max) > best_sq {
                continue;
            }
            if node.left == u32::MAX {
                for slot in node.start..node.start + node.count {
                    let index = self.order[slot as usize] as usize;
                    let (point, bary) = closest_point_triangle(p, &self.triangles[index]);
                    let dist_sq = (p - point).dot(p - point);
                    if dist_sq < best_sq {
                        best_sq = dist_sq;
                        best = Some((index, point, bary));
                    }
                }
            } else {
                // Visit the nearer child last so it pops first.
                let left = self.nodes[node.left as usize];
                let right = self.nodes[node.right as usize];
                let dl = aabb_distance_sq(p, left.min, left.max);
                let dr = aabb_distance_sq(p, right.min, right.max);
                let (far, near) = if dl <= dr {
                    (node.right, node.left)
                } else {
                    (node.left, node.right)
                };
                if depth + 2 <= stack.len() {
                    stack[depth] = far;
                    stack[depth + 1] = near;
                    depth += 2;
                }
            }
        }
        let (triangle, point, barycentric) = best.expect("mesh has triangles");
        ClosestHit {
            distance: best_sq.sqrt(),
            point,
            triangle,
            barycentric,
            pseudo_normal: self.pseudo_normal(triangle, barycentric),
        }
    }

    /// Signed distance: negative inside a closed, consistently
    /// wound mesh. Also returns the closest triangle (for material).
    pub fn signed_distance(&self, p: Vec3) -> (f32, usize) {
        let hit = self.closest(p);
        let sign = if (p - hit.point).dot(hit.pseudo_normal) >= 0.0 {
            1.0
        } else {
            -1.0
        };
        (hit.distance * sign, hit.triangle)
    }

    /// Unsigned distance to the surface (open meshes, shells).
    pub fn unsigned_distance(&self, p: Vec3) -> (f32, usize) {
        let hit = self.closest(p);
        (hit.distance, hit.triangle)
    }

    /// All triangle indices whose AABB overlaps the query box,
    /// via BVH traversal (candidate set for conservative
    /// triangle-box tests).
    pub fn query_box(&self, box_min: Vec3, box_max: Vec3, out: &mut Vec<usize>) {
        out.clear();
        let mut stack = vec![0u32];
        while let Some(node_index) = stack.pop() {
            let node = self.nodes[node_index as usize];
            if node.max.x < box_min.x
                || node.min.x > box_max.x
                || node.max.y < box_min.y
                || node.min.y > box_max.y
                || node.max.z < box_min.z
                || node.min.z > box_max.z
            {
                continue;
            }
            if node.left == u32::MAX {
                for slot in node.start..node.start + node.count {
                    let index = self.order[slot as usize] as usize;
                    let (lo, hi) = self.triangles[index].bounds();
                    if hi.x >= box_min.x
                        && lo.x <= box_max.x
                        && hi.y >= box_min.y
                        && lo.y <= box_max.y
                        && hi.z >= box_min.z
                        && lo.z <= box_max.z
                    {
                        out.push(index);
                    }
                }
            } else {
                stack.push(node.left);
                stack.push(node.right);
            }
        }
    }
}

fn aabb_distance_sq(p: Vec3, min: Vec3, max: Vec3) -> f32 {
    let dx = (min.x - p.x).max(p.x - max.x).max(0.0);
    let dy = (min.y - p.y).max(p.y - max.y).max(0.0);
    let dz = (min.z - p.z).max(p.z - max.z).max(0.0);
    dx * dx + dy * dy + dz * dz
}

fn build_bvh(
    triangles: &[Triangle],
    order: &mut [u32],
    start: usize,
    end: usize,
    nodes: &mut Vec<BvhNode>,
) -> u32 {
    let node_index = nodes.len() as u32;
    nodes.push(BvhNode {
        min: Vec3::ZERO,
        max: Vec3::ZERO,
        left: u32::MAX,
        right: u32::MAX,
        start: start as u32,
        count: (end - start) as u32,
    });
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = Vec3::splat(f32::NEG_INFINITY);
    let mut centroid_lo = Vec3::splat(f32::INFINITY);
    let mut centroid_hi = Vec3::splat(f32::NEG_INFINITY);
    for slot in start..end {
        let tri = &triangles[order[slot] as usize];
        let (tlo, thi) = tri.bounds();
        lo = component_min(lo, tlo);
        hi = component_max(hi, thi);
        centroid_lo = component_min(centroid_lo, tri.centroid());
        centroid_hi = component_max(centroid_hi, tri.centroid());
    }
    nodes[node_index as usize].min = lo;
    nodes[node_index as usize].max = hi;

    let count = end - start;
    if count <= BVH_LEAF_SIZE {
        return node_index;
    }
    let extent = centroid_hi - centroid_lo;
    let axis = if extent.x >= extent.y && extent.x >= extent.z {
        0
    } else if extent.y >= extent.z {
        1
    } else {
        2
    };
    if extent.to_array()[axis] <= 1e-12 {
        return node_index;
    }
    // Median split by centroid along the widest axis: balanced
    // tree, no SAH binning cost at bake time.
    let mid = start + count / 2;
    order[start..end].select_nth_unstable_by(count / 2, |a, b| {
        let ca = triangles[*a as usize].centroid().to_array()[axis];
        let cb = triangles[*b as usize].centroid().to_array()[axis];
        ca.partial_cmp(&cb).unwrap_or(std::cmp::Ordering::Equal)
    });
    let left = build_bvh(triangles, order, start, mid, nodes);
    let right = build_bvh(triangles, order, mid, end, nodes);
    nodes[node_index as usize].left = left;
    nodes[node_index as usize].right = right;
    nodes[node_index as usize].count = 0;
    node_index
}
