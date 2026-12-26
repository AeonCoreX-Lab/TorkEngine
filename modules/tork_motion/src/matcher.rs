//! The runtime matcher: plays the current database frame forward,
//! periodically re-queries against the desired trajectory, and
//! switches frames (with inertialisation) only when the new match
//! is clearly better — hysteresis that stops the character from
//! flickering between near-equal frames every query.

use crate::blend::Inertialiser;
use crate::database::{MatchResult, MotionDatabase, SearchMethod};
use crate::pose::{desired_trajectory, Pose, Vec3};

#[derive(Clone, Copy, Debug)]
pub struct MatcherConfig {
    /// Seconds between re-queries.
    pub query_interval: f32,
    /// A new match must beat the cost of simply continuing by at
    /// least this fraction to trigger a switch (0.2 = 20% better).
    pub switch_margin: f32,
    /// Inertialisation blend time on a switch, seconds.
    pub blend_time: f32,
    pub search: SearchMethod,
}

impl Default for MatcherConfig {
    fn default() -> Self {
        Self {
            query_interval: 0.1,
            switch_margin: 0.2,
            blend_time: 0.25,
            search: SearchMethod::KdTree,
        }
    }
}

/// What the character should do next, from gameplay/input.
#[derive(Clone, Copy, Debug)]
pub struct DesiredMotion {
    /// Desired world-space velocity.
    pub velocity: Vec3,
    /// Desired heading, radians.
    pub yaw: f32,
    /// Max turn rate used to shape the desired trajectory, rad/s.
    pub turn_rate: f32,
}

impl DesiredMotion {
    pub fn still(yaw: f32) -> Self {
        Self { velocity: Vec3::ZERO, yaw, turn_rate: 2.0 }
    }

    pub fn moving(velocity: Vec3, yaw: f32) -> Self {
        Self { velocity, yaw, turn_rate: 2.5 }
    }
}

pub struct MotionMatcher {
    database: MotionDatabase,
    config: MatcherConfig,
    current: usize,
    /// Sub-frame playback time accumulated since `current`.
    playback_time: f32,
    time_since_query: f32,
    inertialiser: Inertialiser,
    last_pose: Option<Pose>,
    switches: u64,
}

impl MotionMatcher {
    /// Start on the best frame for a still character facing +Z.
    pub fn new(database: MotionDatabase, config: MatcherConfig) -> MotionMatcher {
        let start = database
            .frames()
            .first()
            .map(|f| f.pose.clone())
            .unwrap_or_else(|| Pose::new(Vec::new(), Vec3::ZERO, Vec3::ZERO, 0.0));
        let desired = desired_trajectory(
            start.root_position,
            start.yaw,
            Vec3::ZERO,
            start.yaw,
            2.0,
            database.horizons(),
        );
        let current = database
            .query(&start, &desired, config.search)
            .map(|m| m.frame_index)
            .unwrap_or(0);
        MotionMatcher {
            inertialiser: Inertialiser::new(config.blend_time),
            database,
            config,
            current,
            playback_time: 0.0,
            time_since_query: f32::INFINITY,
            last_pose: None,
            switches: 0,
        }
    }

    pub fn database(&self) -> &MotionDatabase {
        &self.database
    }

    pub fn current_frame(&self) -> usize {
        self.current
    }

    pub fn current_clip_name(&self) -> Option<&str> {
        self.database
            .frame(self.current)
            .and_then(|f| self.database.clip_name(f.clip_index))
    }

    /// Number of frame switches since creation (diagnostics).
    pub fn switches(&self) -> u64 {
        self.switches
    }

    /// Advance by `dt` toward the desired motion; returns the pose
    /// to render (inertialised across switches). The returned
    /// pose's root is in database clip space — the caller typically
    /// keeps its own character transform and uses the local joints
    /// plus root velocity/yaw from the pose.
    pub fn update(&mut self, dt: f32, desired: DesiredMotion) -> Pose {
        if dt > 0.0 {
            self.playback_time += dt;
            self.time_since_query += dt;
            // Advance playback within the clip (looping).
            let advanced = self.database.advance(self.current, self.playback_time, true);
            if advanced != self.current {
                self.current = advanced;
                let rate = self
                    .database
                    .frame(self.current)
                    .and_then(|f| self.database.clip_frame_rate(f.clip_index))
                    .unwrap_or(30.0);
                if rate > 0.0 {
                    self.playback_time %= 1.0 / rate;
                } else {
                    self.playback_time = 0.0;
                }
            }
        }

        let current_pose = self
            .database
            .frame(self.current)
            .map(|f| f.pose.clone())
            .unwrap_or_else(|| Pose::new(Vec::new(), Vec3::ZERO, Vec3::ZERO, 0.0));
        // The pose the outside world last saw (post-blend), used
        // as the query pose so matching accounts for the blend.
        let query_pose = self.last_pose.clone().unwrap_or_else(|| current_pose.clone());

        if self.time_since_query >= self.config.query_interval {
            self.time_since_query = 0.0;
            let trajectory = desired_trajectory(
                query_pose.root_position,
                query_pose.yaw,
                desired.velocity,
                desired.yaw,
                desired.turn_rate,
                self.database.horizons(),
            );
            if let Some(best) = self.database.query(&query_pose, &trajectory, self.config.search)
            {
                let continuing_cost = self.continuing_cost(&query_pose, &trajectory);
                if self.should_switch(best, continuing_cost) {
                    self.inertialiser.transition(&query_pose, &self.frame_pose(best));
                    self.current = best.frame_index;
                    self.playback_time = 0.0;
                    self.switches += 1;
                }
            }
        }

        let target = self.interpolated_pose();
        let pose = self.inertialiser.update(&target, dt.max(0.0));
        self.last_pose = Some(pose.clone());
        pose
    }

    /// Current frame interpolated toward the next by the sub-frame
    /// playback remainder, so 30 fps clips stay smooth at higher
    /// update rates. At a clip loop wrap only joints interpolate;
    /// root/yaw would slide backwards across the loop point.
    fn interpolated_pose(&self) -> Pose {
        let current = self.frame_pose(MatchResult { frame_index: self.current, cost: 0.0 });
        let Some(frame) = self.database.frame(self.current) else {
            return current;
        };
        let rate = self.database.clip_frame_rate(frame.clip_index).unwrap_or(30.0);
        if rate <= 0.0 {
            return current;
        }
        let alpha = (self.playback_time * rate).clamp(0.0, 1.0);
        if alpha <= 0.0 {
            return current;
        }
        let next_index = self.database.advance(self.current, 1.0 / rate, true);
        let next = self.frame_pose(MatchResult { frame_index: next_index, cost: 0.0 });
        let mut pose = current.lerp(&next, alpha);
        let wraps = self
            .database
            .frame(next_index)
            .map_or(false, |f| f.frame_index < frame.frame_index);
        if wraps {
            pose.root_position = current.root_position;
            pose.root_velocity = current.root_velocity;
            pose.yaw = current.yaw;
        }
        pose
    }

    fn frame_pose(&self, m: MatchResult) -> Pose {
        self.database
            .frame(m.frame_index)
            .map(|f| f.pose.clone())
            .unwrap_or_else(|| Pose::new(Vec::new(), Vec3::ZERO, Vec3::ZERO, 0.0))
    }

    /// Cost of the frame playback would reach next query interval
    /// if we do nothing — the bar a switch must beat.
    fn continuing_cost(
        &self,
        query_pose: &Pose,
        trajectory: &[crate::pose::TrajectoryPoint],
    ) -> f32 {
        let future = self
            .database
            .advance(self.current, self.config.query_interval, true);
        let Some(frame) = self.database.frame(future) else {
            return f32::INFINITY;
        };
        let query = self.database.query_feature(query_pose, trajectory);
        match self.database.feature(future) {
            Some(feature) => crate::search::distance_sq_early_out(feature, &query, f32::INFINITY),
            None => {
                let _ = frame;
                f32::INFINITY
            }
        }
    }

    fn should_switch(&self, best: MatchResult, continuing_cost: f32) -> bool {
        if best.frame_index == self.current {
            return false;
        }
        // Adjacent frames in the same clip are just playback.
        if let (Some(cur), Some(new)) = (
            self.database.frame(self.current),
            self.database.frame(best.frame_index),
        ) {
            if cur.clip_index == new.clip_index
                && (cur.frame_index as isize - new.frame_index as isize).abs() <= 2
            {
                return false;
            }
        }
        best.cost < continuing_cost * (1.0 - self.config.switch_margin.clamp(0.0, 0.95))
    }
}
