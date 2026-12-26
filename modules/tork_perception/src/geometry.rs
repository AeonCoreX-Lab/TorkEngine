//! 2D geometry primitives: vectors, segments, intersection.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const ZERO: Vec2 = Vec2 { x: 0.0, y: 0.0 };
    pub fn new(x: f32, y: f32) -> Self {
        Vec2 { x, y }
    }
    pub fn dot(self, o: Vec2) -> f32 {
        self.x * o.x + self.y * o.y
    }
    pub fn cross(self, o: Vec2) -> f32 {
        self.x * o.y - self.y * o.x
    }
    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }
    pub fn distance(self, o: Vec2) -> f32 {
        (self - o).length()
    }
    pub fn normalized(self) -> Vec2 {
        let l = self.length();
        if l > 1e-9 {
            Vec2::new(self.x / l, self.y / l)
        } else {
            Vec2::ZERO
        }
    }
    pub fn scale(self, s: f32) -> Vec2 {
        Vec2::new(self.x * s, self.y * s)
    }
}

impl std::ops::Add for Vec2 {
    type Output = Vec2;
    fn add(self, o: Vec2) -> Vec2 {
        Vec2::new(self.x + o.x, self.y + o.y)
    }
}
impl std::ops::Sub for Vec2 {
    type Output = Vec2;
    fn sub(self, o: Vec2) -> Vec2 {
        Vec2::new(self.x - o.x, self.y - o.y)
    }
}

/// Occluder segment (a wall edge projected to the ground plane).
#[derive(Clone, Copy, Debug)]
pub struct Segment {
    pub a: Vec2,
    pub b: Vec2,
}

impl Segment {
    pub fn new(a: Vec2, b: Vec2) -> Self {
        Segment { a, b }
    }
}

/// Do segments p1-p2 and p3-p4 properly intersect? Touching at
/// endpoints does not count (so standing at a wall corner does
/// not block your own sight line), collinear overlap does not
/// count either.
pub fn segments_intersect(p1: Vec2, p2: Vec2, p3: Vec2, p4: Vec2) -> bool {
    let d1 = p2 - p1;
    let d2 = p4 - p3;
    let denom = d1.cross(d2);
    if denom.abs() < 1e-9 {
        return false; // parallel / collinear
    }
    let t = (p3 - p1).cross(d2) / denom;
    let u = (p3 - p1).cross(d1) / denom;
    // Strict interior on both: endpoint grazes are not blocking.
    t > 1e-6 && t < 1.0 - 1e-6 && u > 1e-6 && u < 1.0 - 1e-6
}

/// Shortest distance from point to segment.
pub fn point_segment_distance(p: Vec2, seg: Segment) -> f32 {
    let d = seg.b - seg.a;
    let len2 = d.dot(d);
    if len2 < 1e-12 {
        return p.distance(seg.a);
    }
    let t = ((p - seg.a).dot(d) / len2).clamp(0.0, 1.0);
    p.distance(seg.a + d.scale(t))
}
