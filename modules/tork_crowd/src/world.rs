//! Crowd world: owns agents/obstacles and advances the simulation.
//!
//! Step structure (what makes it parallel-friendly and
//! deterministic): all new velocities are computed from a read-only
//! snapshot of the current state — agent i's computation never reads
//! agent j's *new* velocity — then positions integrate. Computing
//! velocities is therefore embarrassingly parallel, and the parallel
//! result is bit-identical to the sequential one because each agent's
//! arithmetic is independent of which thread runs it and neighbour
//! order is sorted (see `grid`).

use crate::agent::{Agent, Bounds, Obstacle};
use crate::grid::SpatialGrid;
use crate::orca::{orca_half_plane, solve_velocity, HalfPlane};
use crate::vec2::Vec2;

#[derive(Clone, Copy, Debug)]
pub struct CrowdSettings {
    /// How far ahead (seconds) collisions are prevented. Larger =
    /// earlier, smoother avoidance; too large = agents refuse gaps.
    pub time_horizon: f32,
    /// Neighbour search radius (metres). Must cover
    /// `2 * max_radius + 2 * max_speed * time_horizon` to see every
    /// agent that could collide within the horizon; smaller is faster
    /// but can miss fast approachers (documented limit).
    pub neighbour_dist: f32,
    /// Cap on neighbours considered per agent (nearest first).
    pub max_neighbours: usize,
    /// Separate, usually shorter, horizon for static obstacles.
    pub obstacle_time_horizon: f32,
    /// Extra radius (metres) added to every avoidance disc. ORCA's
    /// guarantee is continuous-time; discrete steps can overshoot by
    /// a fraction of a step, and this margin absorbs that.
    pub safety_margin: f32,
    /// Deterministic symmetry breaking, as a fraction of preferred
    /// speed applied to the agent's right. Exact head-on symmetry is
    /// a degenerate case for ORCA (both agents' cheapest escape is
    /// to slow down, forever); RVO2 examples break it with random
    /// jitter. We break it with a fixed keep-right convention
    /// instead, which keeps the step deterministic. 0 disables it
    /// (and reintroduces head-on deadlock).
    pub symmetry_break: f32,
}

impl Default for CrowdSettings {
    fn default() -> Self {
        CrowdSettings {
            time_horizon: 2.0,
            neighbour_dist: 8.0,
            max_neighbours: 12,
            obstacle_time_horizon: 1.0,
            safety_margin: 0.02,
            symmetry_break: 0.03,
        }
    }
}

pub struct CrowdWorld {
    pub agents: Vec<Agent>,
    pub obstacles: Vec<Obstacle>,
    pub bounds: Option<Bounds>,
    pub settings: CrowdSettings,
    step_count: u64,
}

impl CrowdWorld {
    pub fn new(settings: CrowdSettings) -> Self {
        CrowdWorld {
            agents: Vec::new(),
            obstacles: Vec::new(),
            bounds: None,
            settings,
            step_count: 0,
        }
    }

    pub fn add_agent(&mut self, agent: Agent) -> usize {
        self.agents.push(agent);
        self.agents.len() - 1
    }

    pub fn add_obstacle(&mut self, obstacle: Obstacle) {
        self.obstacles.push(obstacle);
    }

    pub fn step_count(&self) -> u64 {
        self.step_count
    }

    /// Sequential step.
    pub fn step(&mut self, dt: f32) {
        let velocities = self.compute_velocities(dt, 1);
        self.integrate(dt, &velocities);
    }

    /// Parallel step using `threads` scoped worker threads.
    /// Bit-identical result to [`CrowdWorld::step`] (tested).
    pub fn step_parallel(&mut self, dt: f32, threads: usize) {
        let velocities = self.compute_velocities(dt, threads.max(1));
        self.integrate(dt, &velocities);
    }

    fn integrate(&mut self, dt: f32, velocities: &[Vec2]) {
        for (agent, &v) in self.agents.iter_mut().zip(velocities) {
            agent.vel = v;
            agent.pos = agent.pos + v * dt;
        }
        self.step_count += 1;
    }

    fn compute_velocities(&self, dt: f32, threads: usize) -> Vec<Vec2> {
        let cell_hint = self
            .agents
            .iter()
            .map(|a| a.radius * 2.0)
            .fold(0.5f32, f32::max);
        let grid = SpatialGrid::build(&self.agents, cell_hint);
        let n = self.agents.len();
        if threads <= 1 || n < 64 {
            let mut scratch = Scratch::default();
            return (0..n)
                .map(|i| self.agent_velocity(i, &grid, dt, &mut scratch))
                .collect();
        }
        let chunk = n.div_ceil(threads);
        let mut out = vec![Vec2::ZERO; n];
        std::thread::scope(|scope| {
            for (chunk_idx, slice) in out.chunks_mut(chunk).enumerate() {
                let grid = &grid;
                scope.spawn(move || {
                    let mut scratch = Scratch::default();
                    for (offset, slot) in slice.iter_mut().enumerate() {
                        *slot =
                            self.agent_velocity(chunk_idx * chunk + offset, grid, dt, &mut scratch);
                    }
                });
            }
        });
        out
    }

    /// New velocity for one agent, from the snapshot only. Pure:
    /// same inputs, same output, any thread.
    fn agent_velocity(&self, id: usize, grid: &SpatialGrid, dt: f32, scratch: &mut Scratch) -> Vec2 {
        let me = &self.agents[id];
        scratch.planes.clear();

        // Only agents that could collide within the horizon need a
        // half-plane; searching further just burns time in dense
        // scenes. (Assumes neighbours are no faster/larger than me;
        // `neighbour_dist` remains the hard cap either way.)
        let reach = (me.radius * 2.0
            + self.settings.safety_margin
            + 2.0 * me.max_speed * self.settings.time_horizon)
            .min(self.settings.neighbour_dist);
        grid.neighbours_into(
            &self.agents,
            id,
            me.pos,
            reach,
            self.settings.max_neighbours,
            &mut scratch.candidates,
            &mut scratch.neighbour_ids,
        );
        // Copy ids out of scratch so planes can borrow scratch mutably.
        let neighbour_ids = std::mem::take(&mut scratch.neighbour_ids);
        for &other_id in &neighbour_ids {
            let other = &self.agents[other_id];
            if let Some(plane) = orca_half_plane(
                me.vel,
                other.pos - me.pos,
                me.vel - other.vel,
                me.radius + other.radius + self.settings.safety_margin,
                0.5,
                self.settings.time_horizon,
                dt,
            ) {
                scratch.planes.push(plane);
            }
        }
        scratch.neighbour_ids = neighbour_ids;

        for obstacle in &self.obstacles {
            // Cheap reject before the full construction.
            let reach = self.settings.neighbour_dist + obstacle.radius;
            if (obstacle.pos - me.pos).length_sq() > reach * reach {
                continue;
            }
            if let Some(plane) = orca_half_plane(
                me.vel,
                obstacle.pos - me.pos,
                me.vel, // obstacle velocity is zero
                me.radius + obstacle.radius + self.settings.safety_margin,
                1.0,
                self.settings.obstacle_time_horizon,
                dt,
            ) {
                scratch.planes.push(plane);
            }
        }

        if let Some(bounds) = self.bounds {
            // Wall half-planes: velocity must not carry the agent's
            // disc across a wall within this step (sliding allowed).
            let inv_dt = 1.0 / dt.max(1e-6);
            let lo = bounds.min + Vec2::new(me.radius, me.radius);
            let hi = bounds.max - Vec2::new(me.radius, me.radius);
            scratch.planes.push(HalfPlane {
                point: Vec2::new((lo.x - me.pos.x) * inv_dt, 0.0),
                normal: Vec2::new(1.0, 0.0),
            });
            scratch.planes.push(HalfPlane {
                point: Vec2::new((hi.x - me.pos.x) * inv_dt, 0.0),
                normal: Vec2::new(-1.0, 0.0),
            });
            scratch.planes.push(HalfPlane {
                point: Vec2::new(0.0, (lo.y - me.pos.y) * inv_dt),
                normal: Vec2::new(0.0, 1.0),
            });
            scratch.planes.push(HalfPlane {
                point: Vec2::new(0.0, (hi.y - me.pos.y) * inv_dt),
                normal: Vec2::new(0.0, -1.0),
            });
        }

        let pref = me.preferred_velocity();
        let pref = if pref.length_sq() > 1e-9 && self.settings.symmetry_break > 0.0 {
            // Keep-right bias, scaled by preferred speed so it fades
            // out as the agent settles on its goal.
            pref - pref.perp().normalized() * (self.settings.symmetry_break * pref.length())
        } else {
            pref
        };
        solve_velocity(pref, me.max_speed, &scratch.planes)
    }

    /// Smallest pairwise gap between agent discs (negative =
    /// overlap). O(n^2); a test/debug invariant probe, not for the
    /// hot path.
    pub fn min_pair_gap(&self) -> f32 {
        let mut best = f32::INFINITY;
        for i in 0..self.agents.len() {
            for j in (i + 1)..self.agents.len() {
                let (a, b) = (&self.agents[i], &self.agents[j]);
                let gap = a.pos.distance(b.pos) - a.radius - b.radius;
                best = best.min(gap);
            }
        }
        best
    }

    pub fn arrived_count(&self) -> usize {
        self.agents.iter().filter(|a| a.arrived()).count()
    }
}

/// Per-worker reusable buffers (one per thread in the parallel step).
#[derive(Default)]
struct Scratch {
    candidates: Vec<(f32, usize)>,
    neighbour_ids: Vec<usize>,
    planes: Vec<HalfPlane>,
}
