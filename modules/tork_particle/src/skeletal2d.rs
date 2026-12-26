//! 2D skeletal mesh deformation: bones with 2D affine transforms,
//! per-vertex bone weights (up to 4 influences), linear-blend
//! skinning of 2D vertices, and strip triangulation for a grid mesh.

/// 2D affine transform: [a b tx; c d ty].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine2 {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub tx: f32,
    pub ty: f32,
}

impl Affine2 {
    pub fn identity() -> Self {
        Self { a: 1.0, b: 0.0, c: 0.0, d: 1.0, tx: 0.0, ty: 0.0 }
    }
    pub fn translation(x: f32, y: f32) -> Self {
        Self { tx: x, ty: y, ..Self::identity() }
    }
    pub fn rotation(angle_rad: f32) -> Self {
        let (s, c) = angle_rad.sin_cos();
        Self { a: c, b: -s, c: s, d: c, tx: 0.0, ty: 0.0 }
    }
    pub fn scale(sx: f32, sy: f32) -> Self {
        Self { a: sx, d: sy, ..Self::identity() }
    }
    /// Compose: apply `other` first, then `self`.
    pub fn compose(self, other: Affine2) -> Affine2 {
        Affine2 {
            a: self.a * other.a + self.b * other.c,
            b: self.a * other.b + self.b * other.d,
            c: self.c * other.a + self.d * other.c,
            d: self.c * other.b + self.d * other.d,
            tx: self.a * other.tx + self.b * other.ty + self.tx,
            ty: self.c * other.tx + self.d * other.ty + self.ty,
        }
    }
    pub fn apply(&self, p: [f32; 2]) -> [f32; 2] {
        [
            self.a * p[0] + self.b * p[1] + self.tx,
            self.c * p[0] + self.d * p[1] + self.ty,
        ]
    }
    pub fn inverse(&self) -> Option<Affine2> {
        let det = self.a * self.d - self.b * self.c;
        if det.abs() < 1e-9 {
            return None;
        }
        let inv = 1.0 / det;
        let a = self.d * inv;
        let b = -self.b * inv;
        let c = -self.c * inv;
        let d = self.a * inv;
        Some(Affine2 {
            a,
            b,
            c,
            d,
            tx: -(a * self.tx + b * self.ty),
            ty: -(c * self.tx + d * self.ty),
        })
    }
}

#[derive(Clone, Debug)]
pub struct Bone2d {
    pub name: &'static str,
    pub parent: Option<usize>,
    /// Local transform relative to parent (bind pose).
    pub bind_local: Affine2,
    /// Current local transform (animated).
    pub local: Affine2,
}

impl Bone2d {
    pub fn new(name: &'static str, parent: Option<usize>, bind_local: Affine2) -> Self {
        Self { name, parent, bind_local, local: bind_local }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Vertex2d {
    pub pos: [f32; 2],
    pub uv: [f32; 2],
    /// (bone index, weight) influences; weights should sum to 1
    /// (normalised during skinning anyway).
    pub influences: [(u16, f32); 4],
}

pub struct Skeleton2d {
    pub bones: Vec<Bone2d>,
}

impl Skeleton2d {
    pub fn new(bones: Vec<Bone2d>) -> Self {
        Self { bones }
    }

    /// World transform of every bone from current locals.
    /// Parents must come before children in the bone list.
    pub fn world_transforms(&self) -> Vec<Affine2> {
        let mut world: Vec<Affine2> = Vec::with_capacity(self.bones.len());
        for bone in &self.bones {
            let w = match bone.parent {
                Some(p) if p < world.len() => world[p].compose(bone.local),
                _ => bone.local,
            };
            world.push(w);
        }
        world
    }

    /// Bind-pose world transforms.
    pub fn bind_world_transforms(&self) -> Vec<Affine2> {
        let mut world: Vec<Affine2> = Vec::with_capacity(self.bones.len());
        for bone in &self.bones {
            let w = match bone.parent {
                Some(p) if p < world.len() => world[p].compose(bone.bind_local),
                _ => bone.bind_local,
            };
            world.push(w);
        }
        world
    }

    /// Skinning matrices: world * inverse(bind world) per bone.
    /// At bind pose these are identity, so vertices do not move.
    pub fn skinning_matrices(&self) -> Vec<Affine2> {
        let world = self.world_transforms();
        let bind = self.bind_world_transforms();
        world
            .iter()
            .zip(bind.iter())
            .map(|(w, b)| match b.inverse() {
                Some(inv) => w.compose(inv),
                None => Affine2::identity(),
            })
            .collect()
    }

    /// Linear-blend skinning of vertices. Returns deformed positions.
    pub fn skin(&self, vertices: &[Vertex2d]) -> Vec<[f32; 2]> {
        let matrices = self.skinning_matrices();
        vertices
            .iter()
            .map(|v| {
                let mut total_w = 0.0f32;
                let mut out = [0.0f32; 2];
                for (bone, weight) in v.influences {
                    if weight <= 0.0 {
                        continue;
                    }
                    if let Some(m) = matrices.get(bone as usize) {
                        let p = m.apply(v.pos);
                        out[0] += p[0] * weight;
                        out[1] += p[1] * weight;
                        total_w += weight;
                    }
                }
                if total_w > 1e-6 {
                    [out[0] / total_w, out[1] / total_w]
                } else {
                    v.pos
                }
            })
            .collect()
    }
}

/// Grid mesh (cols x rows vertices) with triangle indices — the
/// usual starting point for a deformable 2D sprite mesh.
pub fn grid_mesh(cols: usize, rows: usize, width: f32, height: f32) -> (Vec<[f32; 2]>, Vec<u32>) {
    let mut verts = Vec::with_capacity(cols * rows);
    for r in 0..rows {
        for c in 0..cols {
            let x = if cols > 1 { c as f32 / (cols - 1) as f32 * width } else { 0.0 };
            let y = if rows > 1 { r as f32 / (rows - 1) as f32 * height } else { 0.0 };
            verts.push([x, y]);
        }
    }
    let mut idx = Vec::new();
    for r in 0..rows.saturating_sub(1) {
        for c in 0..cols.saturating_sub(1) {
            let a = (r * cols + c) as u32;
            let b = a + 1;
            let d = a + cols as u32;
            let e = d + 1;
            idx.extend_from_slice(&[a, b, d, b, e, d]);
        }
    }
    (verts, idx)
}
