//! Ribbon trails: a triangle strip built from a point history
//! (sword swings, projectiles, vehicle trails), with width/alpha
//! tapering along the trail and camera-facing orientation.

#[derive(Clone, Copy, Debug)]
pub struct RibbonPoint {
    pub pos: [f32; 3],
    pub age: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct RibbonVertex {
    pub pos: [f32; 3],
    pub uv: [f32; 2],
    pub alpha: f32,
}

pub struct Ribbon {
    pub points: Vec<RibbonPoint>,
    pub max_points: usize,
    pub max_age: f32,
    pub width: f32,
    /// Minimum distance between recorded points.
    pub min_segment: f32,
}

impl Ribbon {
    pub fn new(max_points: usize, max_age: f32, width: f32) -> Self {
        Self {
            points: Vec::new(),
            max_points: max_points.max(2),
            max_age,
            width,
            min_segment: 0.05,
        }
    }

    /// Record a new head position (skipped when too close to the
    /// last point, unless the trail is empty).
    pub fn push(&mut self, pos: [f32; 3]) {
        if let Some(last) = self.points.first() {
            let dx = pos[0] - last.pos[0];
            let dy = pos[1] - last.pos[1];
            let dz = pos[2] - last.pos[2];
            if (dx * dx + dy * dy + dz * dz).sqrt() < self.min_segment {
                return;
            }
        }
        self.points.insert(0, RibbonPoint { pos, age: 0.0 });
        self.points.truncate(self.max_points);
    }

    pub fn update(&mut self, dt: f32) {
        for p in &mut self.points {
            p.age += dt;
        }
        self.points.retain(|p| p.age <= self.max_age);
    }

    /// Build a camera-facing triangle strip. Returns vertices in
    /// strip order (two per point); indices via `strip_indices`.
    pub fn build_vertices(&self, camera_pos: [f32; 3]) -> Vec<RibbonVertex> {
        let n = self.points.len();
        let mut out = Vec::with_capacity(n * 2);
        for i in 0..n {
            let p = self.points[i].pos;
            // Tangent from neighbours.
            let next = if i + 1 < n { self.points[i + 1].pos } else { p };
            let prev = if i > 0 { self.points[i - 1].pos } else { p };
            let tangent = norm([prev[0] - next[0], prev[1] - next[1], prev[2] - next[2]]);
            let to_cam = norm([camera_pos[0] - p[0], camera_pos[1] - p[1], camera_pos[2] - p[2]]);
            let side = norm(cross(tangent, to_cam));
            let t = if n > 1 { i as f32 / (n - 1) as f32 } else { 0.0 };
            let age_frac = (self.points[i].age / self.max_age.max(0.001)).clamp(0.0, 1.0);
            let half = self.width * 0.5 * (1.0 - t * 0.8);
            let alpha = (1.0 - t) * (1.0 - age_frac);
            out.push(RibbonVertex {
                pos: [p[0] + side[0] * half, p[1] + side[1] * half, p[2] + side[2] * half],
                uv: [0.0, t],
                alpha,
            });
            out.push(RibbonVertex {
                pos: [p[0] - side[0] * half, p[1] - side[1] * half, p[2] - side[2] * half],
                uv: [1.0, t],
                alpha,
            });
        }
        out
    }

    /// Triangle indices for the strip (two triangles per segment).
    pub fn strip_indices(point_count: usize) -> Vec<u32> {
        let mut idx = Vec::new();
        if point_count < 2 {
            return idx;
        }
        for i in 0..point_count - 1 {
            let a = (i * 2) as u32;
            idx.extend_from_slice(&[a, a + 1, a + 2, a + 1, a + 3, a + 2]);
        }
        idx
    }
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm(v: [f32; 3]) -> [f32; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len < 1e-6 {
        [1.0, 0.0, 0.0]
    } else {
        [v[0] / len, v[1] / len, v[2] / len]
    }
}
