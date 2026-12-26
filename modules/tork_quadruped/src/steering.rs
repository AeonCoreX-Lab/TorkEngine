//! Momentum turning + obstacle avoidance steering.
//! A running animal cannot pivot in place: minimum turn radius
//! grows with speed, so max yaw rate falls. Avoidance adds a
//! tangential push away from circular obstacles ahead.

#[derive(Clone, Copy, Debug)]
pub struct Obstacle {
    pub position: [f32; 2], // x, z
    pub radius_m: f32,
}

/// Minimum turn radius at a speed: tight at walk, wide at gallop.
/// Grows superlinearly so max yaw rate (speed / radius) actually
/// falls at high speed, not just asymptotes.
pub fn min_turn_radius(speed_m_s: f32, base_radius_m: f32, radius_per_speed: f32) -> f32 {
    let v = speed_m_s.abs();
    base_radius_m + radius_per_speed * v * (1.0 + v * 0.25)
}

/// Max yaw rate (rad/s) respecting the turn radius; at standstill
/// the animal can turn in place at `in_place_yaw_rate`.
pub fn max_yaw_rate(
    speed_m_s: f32,
    base_radius_m: f32,
    radius_per_speed: f32,
    in_place_yaw_rate: f32,
) -> f32 {
    let speed = speed_m_s.abs();
    if speed < 0.2 {
        return in_place_yaw_rate;
    }
    let by_radius = speed / min_turn_radius(speed, base_radius_m, radius_per_speed);
    by_radius.min(in_place_yaw_rate)
}

/// Wrap angle to -pi..pi.
pub fn wrap_angle(angle: f32) -> f32 {
    let mut a = angle % std::f32::consts::TAU;
    if a > std::f32::consts::PI {
        a -= std::f32::consts::TAU;
    } else if a < -std::f32::consts::PI {
        a += std::f32::consts::TAU;
    }
    a
}

/// Adjust a desired heading to avoid obstacles: each obstacle
/// within `lookahead_m` ahead pushes the heading away with
/// strength by closeness and how head-on it is. Returns the
/// adjusted heading. Deterministic (obstacles in given order).
pub fn avoid_obstacles(
    position: [f32; 2],
    desired_heading_rad: f32,
    obstacles: &[Obstacle],
    lookahead_m: f32,
    body_radius_m: f32,
) -> f32 {
    let forward = [desired_heading_rad.cos(), desired_heading_rad.sin()];
    let mut push = 0.0f32; // signed yaw adjustment
    for obstacle in obstacles {
        let to_obstacle = [
            obstacle.position[0] - position[0],
            obstacle.position[1] - position[1],
        ];
        let dist = (to_obstacle[0].powi(2) + to_obstacle[1].powi(2)).sqrt();
        let clearance = obstacle.radius_m + body_radius_m;
        if dist > lookahead_m + clearance || dist < 1e-6 {
            continue;
        }
        let dir = [to_obstacle[0] / dist, to_obstacle[1] / dist];
        let ahead = forward[0] * dir[0] + forward[1] * dir[1];
        if ahead <= 0.0 {
            continue; // behind us
        }
        // Lateral sign: obstacle left of heading => steer right.
        let side = forward[0] * dir[1] - forward[1] * dir[0];
        let closeness = 1.0 - ((dist - clearance) / lookahead_m.max(0.01)).clamp(0.0, 1.0);
        let strength = closeness * ahead;
        // Head-on (side ~ 0): pick a side deterministically.
        let sign = if side.abs() < 0.05 { 1.0 } else { side.signum() };
        push -= sign * strength * 1.1;
    }
    wrap_angle(desired_heading_rad + push.clamp(-1.4, 1.4))
}
