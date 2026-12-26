//! Spring-bone chain: a line of particles integrated with verlet
//! and held together by distance constraints solved iteratively
//! (XPBD-style: `stiffness` in 0..=1 scales each constraint
//! correction, so low stiffness stretches like soft cloth and 1.0
//! is near-rigid). Particle 0 is the pinned root (scalp point,
//! waistband, shoulder...) and follows the caller's anchor exactly.
//!
//! This is the classic spring-bone approach used for hair/robe
//! secondary motion: cheap, stable, no full cloth mesh simulation.

use crate::collider::Capsule;
use crate::vec3::Vec3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChainConfig {
    /// Rest length of each segment (metres).
    pub segment_length: f32,
    /// Constraint correction factor per iteration, 0..=1.
    pub stiffness: f32,
    /// Velocity retained per step, 0..=1 (1 = no damping).
    pub damping: f32,
    /// Constraint solver iterations per step.
    pub iterations: u32,
    /// Gravity acceleration (m/s^2), usually (0, -9.8, 0) scaled.
    pub gravity: Vec3,
    /// How strongly wind acceleration moves this chain (area/mass
    /// proxy: robe high, heavy braid low).
    pub wind_factor: f32,
    /// Extra clearance kept from collider surfaces (metres).
    pub skin: f32,
}

impl Default for ChainConfig {
    fn default() -> Self {
        ChainConfig {
            segment_length: 0.1,
            stiffness: 0.9,
            damping: 0.92,
            iterations: 3,
            gravity: Vec3::new(0.0, -9.8, 0.0),
            wind_factor: 0.5,
            skin: 0.005,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Chain {
    pub config: ChainConfig,
    positions: Vec<Vec3>,
    previous: Vec<Vec3>,
}

impl Chain {
    /// Build a chain of `particle_count` particles hanging straight
    /// down from `root` (particle 0 pinned at `root`).
    pub fn new(root: Vec3, particle_count: usize, config: ChainConfig) -> Self {
        let count = particle_count.max(2);
        let mut positions = Vec::with_capacity(count);
        for i in 0..count {
            positions.push(root + Vec3::new(0.0, -config.segment_length * i as f32, 0.0));
        }
        let previous = positions.clone();
        Chain { config, positions, previous }
    }

    /// Build from explicit rest positions (e.g. a braid curve).
    /// Segment rest lengths are taken from `config.segment_length`
    /// for every segment; positions only seed the start pose.
    pub fn from_positions(positions: Vec<Vec3>, config: ChainConfig) -> Self {
        let positions = if positions.len() < 2 {
            vec![Vec3::ZERO, Vec3::new(0.0, -config.segment_length, 0.0)]
        } else {
            positions
        };
        let previous = positions.clone();
        Chain { config, positions, previous }
    }

    pub fn positions(&self) -> &[Vec3] {
        &self.positions
    }

    pub fn tip(&self) -> Vec3 {
        *self.positions.last().expect("chain always has >= 2 particles")
    }

    /// Teleport the whole chain (respawn / cutscene cut): positions
    /// and previous positions move together so no phantom velocity
    /// is injected.
    pub fn teleport(&mut self, delta: Vec3) {
        for p in self.positions.iter_mut().chain(self.previous.iter_mut()) {
            *p = *p + delta;
        }
    }

    /// Advance one step. `root` is the new anchor position for
    /// particle 0; `wind` is a wind acceleration vector (m/s^2)
    /// before the chain's own `wind_factor` is applied; `colliders`
    /// are body capsules to push out of.
    pub fn step(&mut self, dt: f32, root: Vec3, wind: Vec3, colliders: &[Capsule]) {
        if dt <= 0.0 {
            return;
        }
        let cfg = self.config;
        let accel = cfg.gravity + wind * cfg.wind_factor;
        let damping = cfg.damping.clamp(0.0, 1.0);

        // Verlet integration for free particles.
        for i in 1..self.positions.len() {
            let pos = self.positions[i];
            let velocity = (pos - self.previous[i]) * damping;
            self.previous[i] = pos;
            self.positions[i] = pos + velocity + accel * (dt * dt);
        }
        // Root is pinned to the anchor; its previous position tracks
        // the anchor so the first segment feels anchor motion.
        self.previous[0] = self.positions[0];
        self.positions[0] = root;

        // Constraint iterations: distance constraints, then
        // collider push-out, repeated so collisions do not leave
        // the chain stretched.
        let stiffness = cfg.stiffness.clamp(0.0, 1.0);
        for _ in 0..cfg.iterations.max(1) {
            for i in 0..self.positions.len() - 1 {
                let a = self.positions[i];
                let b = self.positions[i + 1];
                let delta = b - a;
                let dist = delta.length();
                if dist < 1e-8 {
                    continue;
                }
                let diff = (dist - cfg.segment_length) / dist * stiffness;
                if i == 0 {
                    // Root pinned: the child takes the full correction.
                    self.positions[i + 1] = b - delta * diff;
                } else {
                    let half = delta * (0.5 * diff);
                    self.positions[i] = a + half;
                    self.positions[i + 1] = b - half;
                }
            }
            for capsule in colliders {
                for i in 1..self.positions.len() {
                    if let Some(pushed) = capsule.push_out(self.positions[i], cfg.skin) {
                        self.positions[i] = pushed;
                    }
                }
            }
            self.positions[0] = root;
        }
    }

    /// Current length of segment `i` (between particles i and i+1).
    pub fn segment_length(&self, i: usize) -> f32 {
        self.positions[i].distance(self.positions[i + 1])
    }

    /// Worst relative stretch over all segments: 0 = perfect rest
    /// length, 0.1 = some segment 10% too long/short. Useful for
    /// tuning and tests.
    pub fn max_stretch(&self) -> f32 {
        let rest = self.config.segment_length;
        if rest <= 0.0 {
            return 0.0;
        }
        (0..self.positions.len() - 1)
            .map(|i| (self.segment_length(i) - rest).abs() / rest)
            .fold(0.0f32, f32::max)
    }
}
