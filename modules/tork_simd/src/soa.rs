//! Structure-of-arrays f32x3 storage: the layout SIMD kernels want
//! and the layout ECS chunk columns can hand over without repacking
//! per entity.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Soa3 {
    pub x: Vec<f32>,
    pub y: Vec<f32>,
    pub z: Vec<f32>,
}

impl Soa3 {
    pub fn new(len: usize) -> Self {
        Self { x: vec![0.0; len], y: vec![0.0; len], z: vec![0.0; len] }
    }
    pub fn from_points(points: &[[f32; 3]]) -> Self {
        let mut s = Self::new(points.len());
        for (i, p) in points.iter().enumerate() {
            s.x[i] = p[0];
            s.y[i] = p[1];
            s.z[i] = p[2];
        }
        s
    }
    pub fn len(&self) -> usize {
        self.x.len()
    }
    pub fn is_empty(&self) -> bool {
        self.x.is_empty()
    }
    pub fn get(&self, i: usize) -> [f32; 3] {
        [self.x[i], self.y[i], self.z[i]]
    }
    pub fn is_consistent(&self) -> bool {
        self.x.len() == self.y.len() && self.y.len() == self.z.len()
    }
}
