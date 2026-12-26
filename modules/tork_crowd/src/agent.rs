//! Agent and static-obstacle data. Plain structs: the game owns
//! rendering/animation, this module only decides velocities.

use crate::vec2::Vec2;

#[derive(Clone, Copy, Debug)]
pub struct Agent {
    pub pos: Vec2,
    pub vel: Vec2,
    pub radius: f32,
    pub max_speed: f32,
    pub goal: Vec2,
    /// Within this distance of the goal the agent is "arrived" and its
    /// preferred velocity decays to zero.
    pub goal_radius: f32,
}

impl Agent {
    pub fn new(pos: Vec2, goal: Vec2, radius: f32, max_speed: f32) -> Self {
        Agent {
            pos,
            vel: Vec2::ZERO,
            radius,
            max_speed,
            goal,
            goal_radius: radius.max(0.1),
        }
    }

    pub fn arrived(&self) -> bool {
        self.pos.distance(self.goal) <= self.goal_radius
    }

    /// Velocity the agent *wants*: straight at the goal at max speed,
    /// easing in over the last metre so agents settle instead of
    /// orbiting the goal point. Avoidance may override this.
    pub fn preferred_velocity(&self) -> Vec2 {
        let to_goal = self.goal - self.pos;
        let dist = to_goal.length();
        if dist <= self.goal_radius {
            return Vec2::ZERO;
        }
        // Full speed until 1 m out, then scale down (but never below
        // 20% until arrival, so dense crowds keep making progress).
        let speed = self.max_speed * (dist.min(1.0)).max(0.2);
        to_goal.normalized() * speed
    }
}

/// A static circular obstacle. Agents take full avoidance
/// responsibility for obstacles (obstacles do not reciprocate).
#[derive(Clone, Copy, Debug)]
pub struct Obstacle {
    pub pos: Vec2,
    pub radius: f32,
}

impl Obstacle {
    pub fn new(pos: Vec2, radius: f32) -> Self {
        Obstacle { pos, radius }
    }
}

/// Axis-aligned world bounds. Agents are kept inside by velocity
/// half-planes (they may slide along walls, never cross them).
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub min: Vec2,
    pub max: Vec2,
}

impl Bounds {
    pub fn new(min: Vec2, max: Vec2) -> Self {
        Bounds { min, max }
    }
}
