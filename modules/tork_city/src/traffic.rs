//! Traffic agents: follow a lane route (waypoints from the lane
//! graph), accelerate toward a desired speed, and brake for a
//! leader vehicle or a red-light stop line. Braking uses the
//! constant-deceleration relation `v = sqrt(2 * a * gap)` — a
//! deliberately simple car-following model, not a traffic
//! microsimulation.

use crate::geom::{clamp, finite, Vec2};

#[derive(Debug, Clone, PartialEq)]
pub struct TrafficAgent {
    pub position: Vec2,
    pub heading: Vec2,
    pub speed: f32,
    pub desired_speed: f32,
    pub accel: f32,
    pub brake_decel: f32,
    /// Minimum bumper gap kept to a leader / stop line, metres.
    pub min_gap: f32,
    route: Vec<Vec2>,
    segment: usize,
    /// Total distance travelled along the route (for gap maths
    /// between agents sharing a route).
    pub progress: f32,
    pub arrived: bool,
}

impl TrafficAgent {
    pub fn new(route: Vec<Vec2>, desired_speed: f32) -> Self {
        let position = route.first().copied().unwrap_or(Vec2::ZERO);
        let heading = if route.len() > 1 {
            route[1].sub(route[0]).normalize_or(Vec2::new(1.0, 0.0))
        } else {
            Vec2::new(1.0, 0.0)
        };
        Self {
            position,
            heading,
            speed: 0.0,
            desired_speed: clamp(desired_speed, 0.0, 60.0),
            accel: 2.5,
            brake_decel: 4.0,
            min_gap: 2.0,
            arrived: route.len() < 2,
            route,
            segment: 0,
            progress: 0.0,
        }
    }

    /// Speed that still allows stopping within `gap` metres.
    pub fn stopping_speed(&self, gap: f32) -> f32 {
        let usable = (finite(gap) - self.min_gap.max(0.0)).max(0.0);
        (2.0 * self.brake_decel.max(0.1) * usable).sqrt()
    }

    /// One tick. `leader_gap` is bumper-to-bumper distance to the
    /// vehicle ahead on the same lane (if any); `stop_distance`
    /// is distance to a red-light stop line the agent must honour
    /// (if any). Returns true on the tick the route completes.
    pub fn step(&mut self, dt: f32, leader_gap: Option<f32>, stop_distance: Option<f32>) -> bool {
        if self.arrived {
            self.speed = 0.0;
            return false;
        }
        let dt = clamp(dt, 0.0, 0.1);
        let mut target = self.desired_speed;
        if let Some(gap) = leader_gap {
            target = target.min(self.stopping_speed(gap));
        }
        if let Some(stop) = stop_distance {
            target = target.min(self.stopping_speed(stop));
        }
        // Accelerate / brake toward target within physical limits.
        let dv = target - self.speed;
        let max_up = self.accel.max(0.0) * dt;
        let max_down = self.brake_decel.max(0.0) * 1.5 * dt;
        self.speed = (self.speed + dv.clamp(-max_down, max_up)).max(0.0);

        let mut travel = self.speed * dt;
        while travel > 0.0 && self.segment + 1 < self.route.len() {
            let target_pt = self.route[self.segment + 1];
            let to = target_pt.sub(self.position);
            let dist = to.length();
            if dist <= travel {
                self.position = target_pt;
                self.progress += dist;
                travel -= dist;
                self.segment += 1;
                if self.segment + 1 < self.route.len() {
                    self.heading = self.route[self.segment + 1]
                        .sub(self.position)
                        .normalize_or(self.heading);
                }
            } else {
                self.heading = to.normalize_or(self.heading);
                self.position = self.position.add(self.heading.scale(travel));
                self.progress += travel;
                travel = 0.0;
            }
        }
        if self.segment + 1 >= self.route.len() {
            self.arrived = true;
            self.speed = 0.0;
            return true;
        }
        false
    }

    /// Remaining route length in metres (approx, from position).
    pub fn remaining(&self) -> f32 {
        let mut total = 0.0;
        let mut at = self.position;
        for pt in self.route.iter().skip(self.segment + 1) {
            total += at.distance(*pt);
            at = *pt;
        }
        total
    }
}

/// Bumper gap between a follower and leader sharing a route,
/// given vehicle length. Negative means overlap (shouldn't happen
/// if both step with this gap fed back in).
pub fn leader_gap(follower: &TrafficAgent, leader: &TrafficAgent, vehicle_length: f32) -> f32 {
    (leader.progress - follower.progress) - vehicle_length.max(0.0)
}
