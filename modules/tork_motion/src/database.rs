//! The motion database: every frame of every clip, each with its
//! future trajectory and its normalised, weighted feature vector,
//! plus the search structures over those features.

use crate::features::{extract, FeatureLayout, FeatureWeights, Normalisation, PcaProjection};
use crate::pose::{Pose, TrajectoryPoint, Vec3};
use crate::procedural::Clip;
use crate::search::{nearest_brute_force, KdTree};

/// Trajectory look-ahead times (seconds) stored per frame.
pub const DEFAULT_HORIZONS: [f32; 4] = [0.2, 0.4, 0.6, 1.0];

/// One database entry: a pose, where it came from, where it goes.
#[derive(Clone, Debug)]
pub struct MotionFrame {
    pub pose: Pose,
    pub trajectory: Vec<TrajectoryPoint>,
    pub clip_index: usize,
    pub frame_index: usize,
    /// Time within the clip, seconds.
    pub time: f32,
}

/// Result of a nearest-neighbour query.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MatchResult {
    pub frame_index: usize,
    /// Weighted squared distance in normalised feature space.
    pub cost: f32,
}

/// How queries search the database.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchMethod {
    /// Linear scan with early-out; best for small databases.
    BruteForce,
    /// Exact KD-tree branch and bound.
    KdTree,
    /// Search in the learned PCA projection (cheaper, approximate
    /// in the original space). Falls back to brute force if no
    /// projection was fitted.
    Projected,
}

pub struct MotionDatabase {
    frames: Vec<MotionFrame>,
    clip_names: Vec<String>,
    clip_frame_ranges: Vec<(usize, usize)>, // [start, end) in frames
    clip_frame_rates: Vec<f32>,
    layout: FeatureLayout,
    weights: FeatureWeights,
    normalisation: Normalisation,
    features: Vec<Vec<f32>>,
    tree: KdTree,
    projection: Option<PcaProjection>,
    projected_features: Vec<Vec<f32>>,
    horizons: Vec<f32>,
}

impl MotionDatabase {
    /// Build from clips: compute each frame's future trajectory by
    /// looking ahead in its clip (wrapping for looping clips,
    /// clamping at the end otherwise), extract features, fit
    /// normalisation, and build the KD-tree.
    pub fn from_clips(clips: &[Clip], weights: FeatureWeights) -> MotionDatabase {
        Self::from_clips_with_horizons(clips, weights, &DEFAULT_HORIZONS)
    }

    pub fn from_clips_with_horizons(
        clips: &[Clip],
        weights: FeatureWeights,
        horizons: &[f32],
    ) -> MotionDatabase {
        let joint_count = clips
            .iter()
            .flat_map(|c| c.frames.iter())
            .map(|f| f.joints.len())
            .max()
            .unwrap_or(0);
        let layout = FeatureLayout { joint_count, trajectory_points: horizons.len() };

        let mut frames = Vec::new();
        let mut clip_names = Vec::new();
        let mut clip_frame_ranges = Vec::new();
        let mut clip_frame_rates = Vec::new();
        for (clip_index, clip) in clips.iter().enumerate() {
            let start = frames.len();
            clip_names.push(clip.name.clone());
            clip_frame_rates.push(clip.frame_rate);
            for (frame_index, pose) in clip.frames.iter().enumerate() {
                let trajectory = horizons
                    .iter()
                    .map(|&h| {
                        let ahead = (h * clip.frame_rate).round() as isize;
                        let mut idx = frame_index as isize + ahead;
                        if clip.looping && !clip.frames.is_empty() {
                            idx = idx.rem_euclid(clip.frames.len() as isize);
                        } else {
                            idx = idx.clamp(0, clip.frames.len().saturating_sub(1) as isize);
                        }
                        let future = &clip.frames[idx as usize];
                        // For looping clips the root may have
                        // travelled past the loop point; extrapolate
                        // by root velocity so the trajectory keeps
                        // moving forward instead of snapping back.
                        let wrapped = clip.looping
                            && frame_index as isize + ahead >= clip.frames.len() as isize;
                        let future_root = if wrapped {
                            pose.root_position + pose.root_velocity * h
                        } else {
                            future.root_position
                        };
                        let local =
                            (future_root - pose.root_position).rotated_y(-pose.yaw);
                        // Same wrap issue for heading: extrapolate
                        // by the frame's yaw rate instead of using
                        // the wrapped frame's yaw.
                        let future_yaw = if wrapped {
                            let next_idx =
                                (frame_index + 1) % clip.frames.len().max(1);
                            let yaw_rate = crate::pose::shortest_angle(
                                clip.frames[next_idx].yaw - pose.yaw,
                            ) * clip.frame_rate;
                            pose.yaw + yaw_rate * h
                        } else {
                            future.yaw
                        };
                        let dir_world =
                            Vec3::new(future_yaw.sin(), 0.0, future_yaw.cos());
                        TrajectoryPoint {
                            position: Vec3::new(local.x, 0.0, local.z),
                            direction: dir_world.rotated_y(-pose.yaw),
                            time_offset: h,
                        }
                    })
                    .collect();
                frames.push(MotionFrame {
                    pose: pose.clone(),
                    trajectory,
                    clip_index,
                    frame_index,
                    time: if clip.frame_rate > 0.0 {
                        frame_index as f32 / clip.frame_rate
                    } else {
                        0.0
                    },
                });
            }
            clip_frame_ranges.push((start, frames.len()));
        }

        let raw: Vec<Vec<f32>> = frames
            .iter()
            .map(|f| extract(&f.pose, &f.trajectory, layout))
            .collect();
        let normalisation = Normalisation::fit_layout(&raw, layout);
        let features: Vec<Vec<f32>> = raw
            .iter()
            .map(|r| normalisation.apply(r, layout, &weights))
            .collect();
        let tree = KdTree::build(&features);

        MotionDatabase {
            frames,
            clip_names,
            clip_frame_ranges,
            clip_frame_rates,
            layout,
            weights,
            normalisation,
            features,
            tree,
            projection: None,
            projected_features: Vec::new(),
            horizons: horizons.to_vec(),
        }
    }

    /// Fit the learned PCA projection over the normalised
    /// features, enabling [`SearchMethod::Projected`].
    pub fn fit_projection(&mut self, components: usize) {
        let projection = PcaProjection::fit(&self.features, components);
        self.projected_features =
            self.features.iter().map(|f| projection.project(f)).collect();
        self.projection = Some(projection);
    }

    pub fn projection(&self) -> Option<&PcaProjection> {
        self.projection.as_ref()
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    pub fn frame(&self, index: usize) -> Option<&MotionFrame> {
        self.frames.get(index)
    }

    pub fn frames(&self) -> &[MotionFrame] {
        &self.frames
    }

    pub fn clip_name(&self, clip_index: usize) -> Option<&str> {
        self.clip_names.get(clip_index).map(|s| s.as_str())
    }

    pub fn layout(&self) -> FeatureLayout {
        self.layout
    }

    pub fn weights(&self) -> FeatureWeights {
        self.weights
    }

    pub fn normalisation(&self) -> &Normalisation {
        &self.normalisation
    }

    pub fn clip_frame_rate(&self, clip_index: usize) -> Option<f32> {
        self.clip_frame_rates.get(clip_index).copied()
    }

    pub fn horizons(&self) -> &[f32] {
        &self.horizons
    }

    /// Normalised, weighted feature vector of a database frame.
    pub fn feature(&self, index: usize) -> Option<&[f32]> {
        self.features.get(index).map(|f| f.as_slice())
    }

    /// Build the query feature for a current pose + desired
    /// trajectory, in the same normalised/weighted space.
    pub fn query_feature(
        &self,
        pose: &Pose,
        desired_trajectory: &[TrajectoryPoint],
    ) -> Vec<f32> {
        let raw = extract(pose, desired_trajectory, self.layout);
        self.normalisation.apply(&raw, self.layout, &self.weights)
    }

    /// Nearest frame to a pose + desired trajectory.
    pub fn query(
        &self,
        pose: &Pose,
        desired_trajectory: &[TrajectoryPoint],
        method: SearchMethod,
    ) -> Option<MatchResult> {
        let query = self.query_feature(pose, desired_trajectory);
        self.query_feature_vector(&query, method)
    }

    pub fn query_feature_vector(
        &self,
        query: &[f32],
        method: SearchMethod,
    ) -> Option<MatchResult> {
        let found = match method {
            SearchMethod::BruteForce => nearest_brute_force(&self.features, query),
            SearchMethod::KdTree => self.tree.nearest(&self.features, query),
            SearchMethod::Projected => match &self.projection {
                Some(projection) => {
                    let projected = projection.project(query);
                    nearest_brute_force(&self.projected_features, &projected)
                }
                None => nearest_brute_force(&self.features, query),
            },
        };
        found.map(|(frame_index, cost)| MatchResult { frame_index, cost })
    }

    /// The frame `dt` seconds after `index` within the same clip,
    /// wrapping for looping clips (all procedural clips loop;
    /// non-looping clips clamp at their last frame). Returns the
    /// new database index.
    pub fn advance(&self, index: usize, dt: f32, looping: bool) -> usize {
        let Some(frame) = self.frames.get(index) else {
            return index;
        };
        let (start, end) = self.clip_frame_ranges[frame.clip_index];
        let count = end - start;
        if count == 0 {
            return index;
        }
        let rate = self.clip_frame_rates[frame.clip_index];
        let steps = (dt * rate).floor() as isize;
        let mut local = frame.frame_index as isize + steps;
        if looping {
            local = local.rem_euclid(count as isize);
        } else {
            local = local.clamp(0, count as isize - 1);
        }
        start + local as usize
    }
}
