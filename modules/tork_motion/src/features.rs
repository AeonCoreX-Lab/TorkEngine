//! Feature vectors: extraction, normalisation, weights and a
//! learned PCA projection.
//!
//! A frame's feature vector concatenates, in order:
//! joint positions (3 each), joint velocities (3 each), then per
//! trajectory point its position (2: x/z) and facing direction
//! (2: x/z). Raw features are normalised per dimension with the
//! database mean/std (so a dimension that barely varies does not
//! dominate, and one that varies a lot does not drown the rest),
//! then scaled by per-group weights. Nearest-neighbour search runs
//! in that weighted, normalised space.
//!
//! "Learned" part: [`PcaProjection`] learns the principal axes of
//! the normalised feature set from the database itself (covariance
//! + power iteration with deflation, own implementation) and can
//! project features down to a few components for cheaper search —
//! the same role the learned embedding plays in Learned Motion
//! Matching, at a much smaller scale. It is not a neural network.

use crate::pose::{Pose, TrajectoryPoint};

/// Per-group weights applied after normalisation. Squared-distance
/// contribution of a group scales with the square of its weight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FeatureWeights {
    pub joint_position: f32,
    pub joint_velocity: f32,
    pub trajectory_position: f32,
    pub trajectory_direction: f32,
}

impl Default for FeatureWeights {
    fn default() -> Self {
        // Trajectory dominates locomotion choice; pose keeps the
        // transition plausible; velocity and facing break ties.
        Self {
            joint_position: 0.35,
            joint_velocity: 0.25,
            trajectory_position: 3.0,
            trajectory_direction: 1.5,
        }
    }
}

/// Layout of a feature vector, so extraction, normalisation and
/// weighting all agree on which slice is which group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FeatureLayout {
    pub joint_count: usize,
    pub trajectory_points: usize,
}

impl FeatureLayout {
    pub fn dimension(&self) -> usize {
        self.joint_count * 6 + self.trajectory_points * 4
    }

    fn weight_for(&self, index: usize, weights: &FeatureWeights) -> f32 {
        let pos_end = self.joint_count * 3;
        let vel_end = pos_end + self.joint_count * 3;
        if index < pos_end {
            weights.joint_position
        } else if index < vel_end {
            weights.joint_velocity
        } else if (index - vel_end) % 4 < 2 {
            weights.trajectory_position
        } else {
            weights.trajectory_direction
        }
    }
}

/// Extract the raw (unnormalised) feature vector for a pose plus
/// its trajectory. Missing joints/points are zero-padded so a
/// query always matches the database layout.
pub fn extract(pose: &Pose, trajectory: &[TrajectoryPoint], layout: FeatureLayout) -> Vec<f32> {
    let mut out = Vec::with_capacity(layout.dimension());
    for i in 0..layout.joint_count {
        let p = pose.joints.get(i).map(|j| j.position).unwrap_or_default();
        out.extend_from_slice(&[p.x, p.y, p.z]);
    }
    for i in 0..layout.joint_count {
        let v = pose.joints.get(i).map(|j| j.velocity).unwrap_or_default();
        out.extend_from_slice(&[v.x, v.y, v.z]);
    }
    for i in 0..layout.trajectory_points {
        match trajectory.get(i) {
            Some(tp) => out.extend_from_slice(&[
                tp.position.x,
                tp.position.z,
                tp.direction.x,
                tp.direction.z,
            ]),
            None => out.extend_from_slice(&[0.0; 4]),
        }
    }
    out
}

/// Per-dimension mean/std computed over a feature set.
#[derive(Clone, Debug)]
pub struct Normalisation {
    pub mean: Vec<f32>,
    pub std_dev: Vec<f32>,
}

impl Normalisation {
    pub fn fit(features: &[Vec<f32>]) -> Normalisation {
        Self::fit_with_floors(features, None)
    }

    /// Fit with per-group std floors from the feature layout.
    /// Trajectory dimensions need a larger floor than joint
    /// dimensions: at the 0.2 s horizon almost every clip is still
    /// near the origin, so the raw std is centimetres and an
    /// unfloored normalisation would make that horizon dominate
    /// the whole search.
    pub fn fit_layout(features: &[Vec<f32>], layout: FeatureLayout) -> Normalisation {
        Self::fit_with_floors(features, Some(layout))
    }

    fn fit_with_floors(
        features: &[Vec<f32>],
        layout: Option<FeatureLayout>,
    ) -> Normalisation {
        let dim = features.first().map_or(0, |f| f.len());
        if features.is_empty() || dim == 0 {
            return Normalisation { mean: vec![0.0; dim], std_dev: vec![1.0; dim] };
        }
        let n = features.len() as f32;
        let mut mean = vec![0.0f32; dim];
        for f in features {
            for (m, &x) in mean.iter_mut().zip(f.iter()) {
                *m += x;
            }
        }
        for m in &mut mean {
            *m /= n;
        }
        let mut var = vec![0.0f32; dim];
        for f in features {
            for (i, &x) in f.iter().enumerate() {
                let d = x - mean[i];
                var[i] += d * d;
            }
        }
        // Floor the std so near-constant dimensions (e.g. pelvis
        // local height, identically 0) do not explode: a dimension
        // varying by less than the floor is treated as varying by
        // that much, so small query noise on it stays a small
        // cost instead of dominating the search.
        let floor_for = |i: usize| -> f32 {
            match layout {
                None => 0.05,
                Some(layout) => {
                    let pos_end = layout.joint_count * 3;
                    let vel_end = pos_end + layout.joint_count * 3;
                    if i < pos_end {
                        0.05
                    } else if i < vel_end {
                        0.1
                    } else if (i - vel_end) % 4 < 2 {
                        0.3
                    } else {
                        0.3
                    }
                }
            }
        };
        let std_dev = var
            .iter()
            .enumerate()
            .map(|(i, &v)| (v / n).sqrt().max(floor_for(i)))
            .collect();
        Normalisation { mean, std_dev }
    }

    /// Normalise then apply per-group weights: the space search
    /// actually runs in.
    pub fn apply(
        &self,
        raw: &[f32],
        layout: FeatureLayout,
        weights: &FeatureWeights,
    ) -> Vec<f32> {
        raw.iter()
            .enumerate()
            .map(|(i, &x)| {
                let mean = self.mean.get(i).copied().unwrap_or(0.0);
                let std = self.std_dev.get(i).copied().unwrap_or(1.0);
                (x - mean) / std * layout.weight_for(i, weights)
            })
            .collect()
    }
}

/// Learned linear projection onto the top principal components of
/// a feature set. Components are orthonormal; projecting keeps the
/// directions of greatest variance, which for motion features are
/// the ones that distinguish gaits/speeds/directions.
#[derive(Clone, Debug)]
pub struct PcaProjection {
    /// Mean of the (already normalised/weighted) training features.
    pub mean: Vec<f32>,
    /// One unit vector per component, highest variance first.
    pub components: Vec<Vec<f32>>,
    /// Variance explained by each component (eigenvalue).
    pub variances: Vec<f32>,
}

impl PcaProjection {
    /// Fit up to `components` principal axes by power iteration on
    /// the covariance matrix with deflation. Deterministic: the
    /// start vector is fixed, so the same database always learns
    /// the same projection.
    pub fn fit(features: &[Vec<f32>], components: usize) -> PcaProjection {
        let dim = features.first().map_or(0, |f| f.len());
        if features.is_empty() || dim == 0 || components == 0 {
            return PcaProjection {
                mean: vec![0.0; dim],
                components: Vec::new(),
                variances: Vec::new(),
            };
        }
        let n = features.len() as f32;
        let mut mean = vec![0.0f32; dim];
        for f in features {
            for (m, &x) in mean.iter_mut().zip(f.iter()) {
                *m += x;
            }
        }
        for m in &mut mean {
            *m /= n;
        }
        // Covariance (dim x dim), row-major.
        let mut cov = vec![0.0f32; dim * dim];
        for f in features {
            for i in 0..dim {
                let di = f[i] - mean[i];
                if di == 0.0 {
                    continue;
                }
                for j in 0..dim {
                    cov[i * dim + j] += di * (f[j] - mean[j]) / n;
                }
            }
        }

        let mut comps: Vec<Vec<f32>> = Vec::new();
        let mut vars: Vec<f32> = Vec::new();
        for c in 0..components.min(dim) {
            // Deterministic start: ramp vector, orthogonalised
            // against components already found.
            let mut v: Vec<f32> = (0..dim).map(|i| 1.0 + ((i + c) % 7) as f32 * 0.13).collect();
            orthogonalise(&mut v, &comps);
            if !normalise(&mut v) {
                break;
            }
            let mut eigenvalue = 0.0f32;
            for _ in 0..200 {
                let mut w = mat_vec(&cov, &v, dim);
                orthogonalise(&mut w, &comps);
                let norm = length(&w);
                if norm < 1e-9 {
                    eigenvalue = 0.0;
                    break;
                }
                eigenvalue = norm;
                for x in &mut w {
                    *x /= norm;
                }
                let delta: f32 = w.iter().zip(v.iter()).map(|(a, b)| (a - b).abs()).sum();
                v = w;
                if delta < 1e-7 {
                    break;
                }
            }
            if eigenvalue < 1e-10 {
                break;
            }
            // Deflate so the next component is the next axis.
            for i in 0..dim {
                for j in 0..dim {
                    cov[i * dim + j] -= eigenvalue * v[i] * v[j];
                }
            }
            comps.push(v);
            vars.push(eigenvalue);
        }
        PcaProjection { mean, components: comps, variances: vars }
    }

    pub fn project(&self, feature: &[f32]) -> Vec<f32> {
        self.components
            .iter()
            .map(|comp| {
                comp.iter()
                    .zip(feature.iter().zip(self.mean.iter()))
                    .map(|(c, (x, m))| c * (x - m))
                    .sum()
            })
            .collect()
    }

    /// Reconstruct an approximation of a feature from its
    /// projection (for measuring information kept).
    pub fn reconstruct(&self, projected: &[f32]) -> Vec<f32> {
        let mut out = self.mean.clone();
        for (comp, &coef) in self.components.iter().zip(projected.iter()) {
            for (o, &c) in out.iter_mut().zip(comp.iter()) {
                *o += coef * c;
            }
        }
        out
    }
}

fn mat_vec(matrix: &[f32], v: &[f32], dim: usize) -> Vec<f32> {
    (0..dim)
        .map(|i| (0..dim).map(|j| matrix[i * dim + j] * v[j]).sum())
        .collect()
}

fn length(v: &[f32]) -> f32 {
    v.iter().map(|x| x * x).sum::<f32>().sqrt()
}

fn normalise(v: &mut [f32]) -> bool {
    let len = length(v);
    if len < 1e-9 {
        return false;
    }
    for x in v.iter_mut() {
        *x /= len;
    }
    true
}

fn orthogonalise(v: &mut [f32], against: &[Vec<f32>]) {
    for comp in against {
        let d: f32 = v.iter().zip(comp.iter()).map(|(a, b)| a * b).sum();
        for (x, &c) in v.iter_mut().zip(comp.iter()) {
            *x -= d * c;
        }
    }
}
