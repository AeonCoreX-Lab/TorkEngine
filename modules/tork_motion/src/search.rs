//! Nearest-neighbour search over feature vectors: an exact
//! KD-tree (branch and bound) and a brute-force scan with
//! early-out, which agree by construction and cross-check each
//! other in tests. The brute-force path is often faster for the
//! small databases a single character uses; the tree wins as the
//! database grows.

/// Squared Euclidean distance with early-out: returns as soon as
/// the partial sum exceeds `best`, so hopeless candidates cost
/// only a few dimensions.
pub fn distance_sq_early_out(a: &[f32], b: &[f32], best: f32) -> f32 {
    let mut sum = 0.0f32;
    for (x, y) in a.iter().zip(b.iter()) {
        let d = x - y;
        sum += d * d;
        if sum >= best {
            return sum;
        }
    }
    sum
}

/// Exact nearest neighbour by linear scan. Returns
/// `(index, squared_distance)`.
pub fn nearest_brute_force(features: &[Vec<f32>], query: &[f32]) -> Option<(usize, f32)> {
    let mut best: Option<(usize, f32)> = None;
    for (i, f) in features.iter().enumerate() {
        let limit = best.map_or(f32::INFINITY, |(_, d)| d);
        let d = distance_sq_early_out(f, query, limit);
        if best.map_or(true, |(_, bd)| d < bd) {
            best = Some((i, d));
        }
    }
    best
}

struct Node {
    index: usize,
    axis: usize,
    left: Option<Box<Node>>,
    right: Option<Box<Node>>,
}

/// Exact KD-tree over a fixed feature set. Splits on the axis of
/// greatest spread at the median, so the tree stays balanced even
/// when features cluster (idle frames, say).
pub struct KdTree {
    root: Option<Box<Node>>,
    dimension: usize,
}

impl KdTree {
    pub fn build(features: &[Vec<f32>]) -> KdTree {
        let dimension = features.first().map_or(0, |f| f.len());
        let mut indices: Vec<usize> = (0..features.len()).collect();
        let root = Self::build_rec(features, &mut indices, dimension);
        KdTree { root, dimension }
    }

    fn build_rec(
        features: &[Vec<f32>],
        indices: &mut [usize],
        dimension: usize,
    ) -> Option<Box<Node>> {
        if indices.is_empty() || dimension == 0 {
            return None;
        }
        // Axis of greatest spread.
        let mut axis = 0;
        let mut best_spread = f32::NEG_INFINITY;
        for a in 0..dimension {
            let mut lo = f32::INFINITY;
            let mut hi = f32::NEG_INFINITY;
            for &i in indices.iter() {
                lo = lo.min(features[i][a]);
                hi = hi.max(features[i][a]);
            }
            if hi - lo > best_spread {
                best_spread = hi - lo;
                axis = a;
            }
        }
        indices.sort_by(|&a, &b| {
            features[a][axis]
                .partial_cmp(&features[b][axis])
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let mid = indices.len() / 2;
        let (left, rest) = indices.split_at_mut(mid);
        let (node_index, right) = rest.split_first_mut().unwrap();
        Some(Box::new(Node {
            index: *node_index,
            axis,
            left: Self::build_rec(features, left, dimension),
            right: Self::build_rec(features, right, dimension),
        }))
    }

    /// Exact nearest neighbour: `(index, squared_distance)`.
    pub fn nearest(&self, features: &[Vec<f32>], query: &[f32]) -> Option<(usize, f32)> {
        let root = self.root.as_ref()?;
        let mut best = (root.index, f32::INFINITY);
        Self::nearest_rec(root, features, query, &mut best);
        Some(best)
    }

    fn nearest_rec(
        node: &Node,
        features: &[Vec<f32>],
        query: &[f32],
        best: &mut (usize, f32),
    ) {
        let point = &features[node.index];
        let d = distance_sq_early_out(point, query, best.1);
        if d < best.1 {
            *best = (node.index, d);
        }
        let axis = node.axis;
        let diff = query.get(axis).copied().unwrap_or(0.0) - point[axis];
        let (near, far) = if diff < 0.0 {
            (&node.left, &node.right)
        } else {
            (&node.right, &node.left)
        };
        if let Some(child) = near {
            Self::nearest_rec(child, features, query, best);
        }
        // The far side can only win if the splitting plane is
        // closer than the current best.
        if diff * diff < best.1 {
            if let Some(child) = far {
                Self::nearest_rec(child, features, query, best);
            }
        }
    }

    pub fn dimension(&self) -> usize {
        self.dimension
    }
}
