//! tork_fracture — destruction/fracture for TorkEngine.
//!
//! Own Rust implementation inspired by NVIDIA Blast concepts
//! (chunk hierarchy + bond graph); no Blast code used. A box is
//! split by a 3D Voronoi diagram of seed points: each cell is the
//! box clipped by bisector planes (Sutherland–Hodgman on convex
//! polyhedron faces), giving convex chunks with volume, centroid,
//! and a bond graph between neighbouring chunks. Damage breaks
//! bonds; connected components become rigid bodies for Jolt.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }
    pub fn dot(self, o: Vec3) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    pub fn sub(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
    pub fn add(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
    pub fn scale(self, s: f32) -> Vec3 {
        Vec3::new(self.x * s, self.y * s, self.z * s)
    }
    pub fn cross(self, o: Vec3) -> Vec3 {
        Vec3::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }
    pub fn len(self) -> f32 {
        self.dot(self).sqrt()
    }
}

/// Convex polyhedron as polygon faces (CCW from outside).
#[derive(Clone, Debug)]
pub struct Polyhedron {
    pub faces: Vec<Vec<Vec3>>,
}

impl Polyhedron {
    pub fn box_from(min: Vec3, max: Vec3) -> Self {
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
        let idx: [[usize; 4]; 6] = [
            [0, 3, 2, 1],
            [4, 5, 6, 7],
            [0, 1, 5, 4],
            [2, 3, 7, 6],
            [1, 2, 6, 5],
            [3, 0, 4, 7],
        ];
        Self {
            faces: idx.iter().map(|f| f.iter().map(|&i| c[i]).collect()).collect(),
        }
    }

    /// Clip by plane n·x <= d. Returns None if fully clipped away.
    pub fn clip(&self, n: Vec3, d: f32) -> Option<Polyhedron> {
        let mut faces: Vec<Vec<Vec3>> = Vec::new();
        let mut cap: Vec<Vec3> = Vec::new();
        for face in &self.faces {
            let mut out: Vec<Vec3> = Vec::new();
            for i in 0..face.len() {
                let a = face[i];
                let b = face[(i + 1) % face.len()];
                let da = n.dot(a) - d;
                let db = n.dot(b) - d;
                if da <= 1e-6 {
                    out.push(a);
                }
                if (da < 0.0) != (db < 0.0) && (da - db).abs() > 1e-9 {
                    let t = da / (da - db);
                    let p = a.add(b.sub(a).scale(t));
                    out.push(p);
                    cap.push(p);
                }
            }
            if out.len() >= 3 {
                faces.push(out);
            }
        }
        if faces.is_empty() {
            return None;
        }
        // Cap face from intersection points, sorted around centroid
        // in the plane basis, wound so its normal is +n.
        if cap.len() >= 3 {
            let centroid = cap
                .iter()
                .fold(Vec3::new(0.0, 0.0, 0.0), |s, &p| s.add(p))
                .scale(1.0 / cap.len() as f32);
            let helper = if n.x.abs() < 0.9 {
                Vec3::new(1.0, 0.0, 0.0)
            } else {
                Vec3::new(0.0, 1.0, 0.0)
            };
            let u = n.cross(helper);
            let u = u.scale(1.0 / u.len().max(1e-9));
            let v = n.cross(u);
            cap.sort_by(|a, b| {
                let aa = a.sub(centroid);
                let bb = b.sub(centroid);
                aa.dot(v)
                    .atan2(aa.dot(u))
                    .partial_cmp(&bb.dot(v).atan2(bb.dot(u)))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            cap.dedup_by(|a, b| a.sub(*b).len() < 1e-5);
            if cap.len() >= 3 {
                faces.push(cap);
            }
        }
        Some(Polyhedron { faces })
    }

    pub fn volume(&self) -> f32 {
        let mut vol = 0.0;
        for face in &self.faces {
            for i in 1..face.len().saturating_sub(1) {
                vol += face[0].dot(face[i].cross(face[i + 1])) / 6.0;
            }
        }
        vol.abs()
    }

    pub fn centroid(&self) -> Vec3 {
        let mut sum = Vec3::new(0.0, 0.0, 0.0);
        let mut count = 0usize;
        for face in &self.faces {
            for &p in face {
                sum = sum.add(p);
                count += 1;
            }
        }
        if count == 0 {
            sum
        } else {
            sum.scale(1.0 / count as f32)
        }
    }

    pub fn vertices(&self) -> Vec<Vec3> {
        let mut out: Vec<Vec3> = Vec::new();
        for face in &self.faces {
            for &p in face {
                if !out.iter().any(|&q| q.sub(p).len() < 1e-5) {
                    out.push(p);
                }
            }
        }
        out
    }
}

#[derive(Clone, Debug)]
pub struct Chunk {
    pub poly: Polyhedron,
    pub seed: Vec3,
    pub volume: f32,
    pub centroid: Vec3,
}

#[derive(Clone, Copy, Debug)]
pub struct Bond {
    pub a: usize,
    pub b: usize,
    /// Break threshold (damage units); scaled by shared face area.
    pub strength: f32,
    pub broken: bool,
}

pub struct Fracture {
    pub chunks: Vec<Chunk>,
    pub bonds: Vec<Bond>,
}

/// Deterministic RNG for seed placement.
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed | 1)
    }
    pub fn next_f32(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// Fracture a box into Voronoi chunks around `seeds`.
/// `bond_strength_per_area` scales bond break thresholds.
pub fn fracture_box(
    min: Vec3,
    max: Vec3,
    seeds: &[Vec3],
    bond_strength_per_area: f32,
) -> Fracture {
    let base = Polyhedron::box_from(min, max);
    let mut chunks = Vec::new();
    let mut kept_seeds: Vec<Vec3> = Vec::new();
    for (i, &seed) in seeds.iter().enumerate() {
        let mut cell = Some(base.clone());
        for (j, &other) in seeds.iter().enumerate() {
            if i == j {
                continue;
            }
            // Keep points closer to seed than to other:
            // (other-seed)·x <= (|other|^2 - |seed|^2)/2
            let n = other.sub(seed);
            let d = (other.dot(other) - seed.dot(seed)) / 2.0;
            cell = cell.and_then(|c| c.clip(n, d));
            if cell.is_none() {
                break;
            }
        }
        if let Some(poly) = cell {
            let volume = poly.volume();
            if volume > 1e-7 {
                kept_seeds.push(seed);
                chunks.push(Chunk {
                    centroid: poly.centroid(),
                    poly,
                    seed,
                    volume,
                });
            }
        }
    }
    // Bonds between chunks whose seeds are near neighbours
    // (distance below 1.6x mean spacing estimate).
    let mut bonds = Vec::new();
    if chunks.len() > 1 {
        let total_vol: f32 = chunks.iter().map(|c| c.volume).sum();
        let spacing = (total_vol / chunks.len() as f32).cbrt();
        for a in 0..chunks.len() {
            for b in (a + 1)..chunks.len() {
                let dist = kept_seeds[a].sub(kept_seeds[b]).len();
                if dist < spacing * 1.9 {
                    let area = (spacing * spacing) * (1.9 - dist / spacing).max(0.05);
                    bonds.push(Bond {
                        a,
                        b,
                        strength: area * bond_strength_per_area,
                        broken: false,
                    });
                }
            }
        }
    }
    Fracture { chunks, bonds }
}

/// Random seeds inside a box (deterministic per rng seed).
pub fn random_seeds(min: Vec3, max: Vec3, count: usize, rng_seed: u64) -> Vec<Vec3> {
    let mut rng = Rng::new(rng_seed);
    (0..count)
        .map(|_| {
            Vec3::new(
                min.x + rng.next_f32() * (max.x - min.x),
                min.y + rng.next_f32() * (max.y - min.y),
                min.z + rng.next_f32() * (max.z - min.z),
            )
        })
        .collect()
}

impl Fracture {
    /// Apply radial damage at a point; breaks bonds whose midpoint
    /// is within radius and damage exceeds strength. Returns the
    /// number of newly broken bonds.
    pub fn apply_damage(&mut self, center: Vec3, radius: f32, damage: f32) -> usize {
        let mut broken = 0;
        for bond in &mut self.bonds {
            if bond.broken {
                continue;
            }
            let mid = self.chunks[bond.a]
                .centroid
                .add(self.chunks[bond.b].centroid)
                .scale(0.5);
            let dist = mid.sub(center).len();
            if dist < radius {
                let falloff = 1.0 - dist / radius;
                if damage * falloff > bond.strength {
                    bond.broken = true;
                    broken += 1;
                }
            }
        }
        broken
    }

    /// Connected components over unbroken bonds = rigid bodies.
    pub fn components(&self) -> Vec<Vec<usize>> {
        let n = self.chunks.len();
        let mut parent: Vec<usize> = (0..n).collect();
        fn find(p: &mut [usize], mut x: usize) -> usize {
            while p[x] != x {
                p[x] = p[p[x]];
                x = p[x];
            }
            x
        }
        for bond in &self.bonds {
            if !bond.broken {
                let (ra, rb) = (find(&mut parent, bond.a), find(&mut parent, bond.b));
                if ra != rb {
                    parent[ra] = rb;
                }
            }
        }
        let mut groups: std::collections::HashMap<usize, Vec<usize>> = Default::default();
        for i in 0..n {
            let r = find(&mut parent, i);
            groups.entry(r).or_default().push(i);
        }
        let mut out: Vec<Vec<usize>> = groups.into_values().collect();
        out.sort_by_key(|g| std::cmp::Reverse(g.len()));
        out
    }
}
