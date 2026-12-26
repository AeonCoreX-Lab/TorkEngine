//! Pedestrian flow: waypoint walking with density-dependent speed
//! (the classic fundamental-diagram shape: free-flow speed until
//! crowding, then a fall toward zero at jam density) and signal-
//! gated road crossings.

use crate::geom::{clamp, clamp01, Vec2};

/// Jam density in persons/m^2 where flow effectively stops.
pub const JAM_DENSITY: f32 = 5.4;
/// Density below which pedestrians walk at free-flow speed.
pub const FREE_FLOW_DENSITY: f32 = 0.6;

/// Speed factor in `[0, 1]` for a crowd density (persons/m^2).
pub fn density_speed_factor(density: f32) -> f32 {
    let d = clamp(density, 0.0, JAM_DENSITY);
    if d <= FREE_FLOW_DENSITY {
        1.0
    } else {
        clamp01(1.0 - (d - FREE_FLOW_DENSITY) / (JAM_DENSITY - FREE_FLOW_DENSITY))
    }
}

/// Density of `count` pedestrians in an area, persons/m^2.
pub fn density_in_area(count: usize, area_m2: f32) -> f32 {
    if area_m2 <= 0.0 {
        return JAM_DENSITY;
    }
    count as f32 / area_m2
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PedWaypoint {
    pub position: Vec2,
    /// True if reaching this waypoint means stepping onto a road
    /// crossing: the agent waits here until the signal allows.
    pub crossing_entry: bool,
}
impl PedWaypoint {
    pub fn walk(position: Vec2) -> Self {
        Self { position, crossing_entry: false }
    }
    pub fn crossing(position: Vec2) -> Self {
        Self { position, crossing_entry: true }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pedestrian {
    pub position: Vec2,
    pub base_speed: f32,
    pub speed: f32,
    route: Vec<PedWaypoint>,
    next: usize,
    pub arrived: bool,
    /// Waiting at a crossing for the signal.
    pub waiting: bool,
    /// Already stepped onto the crossing: finish crossing even if
    /// the signal turns red mid-crossing.
    crossing_started: bool,
}

impl Pedestrian {
    pub fn new(route: Vec<PedWaypoint>, base_speed: f32) -> Self {
        let position = route.first().map(|w| w.position).unwrap_or(Vec2::ZERO);
        Self {
            position,
            base_speed: clamp(base_speed, 0.0, 4.0),
            speed: 0.0,
            arrived: route.len() < 2,
            route,
            next: 1,
            waiting: false,
            crossing_started: false,
        }
    }

    /// One tick. `density` is local crowd density (persons/m^2);
    /// `crossing_allowed` is the signal state for the crossing the
    /// agent is about to enter. Returns true on arrival.
    pub fn step(&mut self, dt: f32, density: f32, crossing_allowed: bool) -> bool {
        if self.arrived {
            self.speed = 0.0;
            return false;
        }
        let dt = clamp(dt, 0.0, 0.1);
        self.speed = self.base_speed * density_speed_factor(density);
        let mut travel = self.speed * dt;
        self.waiting = false;
        while travel > 0.0 && self.next < self.route.len() {
            let wp = self.route[self.next];
            if wp.crossing_entry && !crossing_allowed && !self.crossing_started {
                self.waiting = true;
                self.speed = 0.0;
                return false;
            }
            if wp.crossing_entry {
                self.crossing_started = true;
            }
            let to = wp.position.sub(self.position);
            let dist = to.length();
            if dist > travel {
                self.position = self.position.add(to.normalize_or(Vec2::new(1.0, 0.0)).scale(travel));
                travel = 0.0;
            } else {
                // Reaching the waypoint: if the *following* leg is a
                // crossing entry we may have to wait at this kerb.
                self.position = wp.position;
                travel -= dist;
                self.next += 1;
                if wp.crossing_entry {
                    self.crossing_started = false;
                }
            }
        }
        if self.next >= self.route.len() {
            self.arrived = true;
            self.speed = 0.0;
            return true;
        }
        false
    }
}
