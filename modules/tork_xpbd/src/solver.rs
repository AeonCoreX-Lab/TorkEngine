//! XPBD solver core.
//!
//! Method: Macklin, Müller, Chentanez, "XPBD: Position-Based
//! Simulation of Compliant Constrained Dynamics" (2016) and the
//! small-steps follow-up (Macklin et al. 2019): many substeps with
//! one Gauss-Seidel constraint pass each, compliance alpha giving
//! stiffness independent of iteration count and timestep. Own
//! implementation from the papers; no third-party code.

use crate::vec3::Vec3;

#[derive(Clone, Copy, Debug)]
pub struct Particle {
    pub pos: Vec3,
    pub prev: Vec3,
    pub vel: Vec3,
    /// 0.0 = pinned (infinite mass).
    pub inv_mass: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct DistanceConstraint {
    pub a: usize,
    pub b: usize,
    pub rest: f32,
    /// XPBD compliance alpha (m/N). 0 = rigid; larger = stretchier.
    pub compliance: f32,
    lambda: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct SolverSettings {
    pub gravity: Vec3,
    /// Velocity damping factor per second (0 = none).
    pub damping: f32,
    pub substeps: u32,
    /// Optional ground plane y = ground_y with friction 0..1.
    pub ground_y: Option<f32>,
    pub ground_friction: f32,
}

impl Default for SolverSettings {
    fn default() -> Self {
        Self {
            gravity: Vec3::new(0.0, -9.81, 0.0),
            damping: 0.1,
            substeps: 20,
            ground_y: None,
            ground_friction: 0.5,
        }
    }
}

#[derive(Default)]
pub struct XpbdWorld {
    pub particles: Vec<Particle>,
    pub constraints: Vec<DistanceConstraint>,
    pub settings: SolverSettings,
}

impl XpbdWorld {
    pub fn new(settings: SolverSettings) -> Self {
        Self { particles: Vec::new(), constraints: Vec::new(), settings }
    }

    pub fn add_particle(&mut self, pos: Vec3, mass: f32) -> usize {
        let inv_mass = if mass > 0.0 { 1.0 / mass } else { 0.0 };
        self.particles.push(Particle { pos, prev: pos, vel: Vec3::ZERO, inv_mass });
        self.particles.len() - 1
    }

    pub fn pin(&mut self, i: usize) {
        self.particles[i].inv_mass = 0.0;
        self.particles[i].vel = Vec3::ZERO;
    }

    pub fn add_distance(&mut self, a: usize, b: usize, compliance: f32) {
        let rest = (self.particles[a].pos - self.particles[b].pos).length();
        self.constraints.push(DistanceConstraint { a, b, rest, compliance, lambda: 0.0 });
    }

    pub fn add_distance_rest(&mut self, a: usize, b: usize, rest: f32, compliance: f32) {
        self.constraints.push(DistanceConstraint { a, b, rest, compliance, lambda: 0.0 });
    }

    /// Advance the simulation by dt seconds (split into substeps).
    pub fn step(&mut self, dt: f32) {
        if dt <= 0.0 || self.particles.is_empty() {
            return;
        }
        let substeps = self.settings.substeps.max(1);
        let h = dt / substeps as f32;
        for _ in 0..substeps {
            self.substep(h);
        }
    }

    fn substep(&mut self, h: f32) {
        let s = self.settings;
        // Integrate forces, predict positions.
        for p in &mut self.particles {
            if p.inv_mass == 0.0 {
                p.prev = p.pos;
                continue;
            }
            p.vel += s.gravity * h;
            p.vel = p.vel * (1.0 / (1.0 + s.damping * h));
            p.prev = p.pos;
            p.pos += p.vel * h;
        }
        // Solve constraints (one Gauss-Seidel pass, XPBD lambda).
        for c in &mut self.constraints {
            c.lambda = 0.0;
        }
        let alpha_scale = 1.0 / (h * h);
        for ci in 0..self.constraints.len() {
            let c = self.constraints[ci];
            let (pa, pb) = (self.particles[c.a], self.particles[c.b]);
            let w = pa.inv_mass + pb.inv_mass;
            if w == 0.0 {
                continue;
            }
            let delta = pa.pos - pb.pos;
            let dist = delta.length();
            if dist < 1e-9 {
                continue;
            }
            let n = delta * (1.0 / dist);
            let err = dist - c.rest;
            let alpha = c.compliance * alpha_scale;
            let d_lambda = (-err - alpha * c.lambda) / (w + alpha);
            self.constraints[ci].lambda += d_lambda;
            let corr = n * d_lambda;
            self.particles[c.a].pos += corr * pa.inv_mass;
            self.particles[c.b].pos -= corr * pb.inv_mass;
        }
        // Ground plane collision.
        if let Some(gy) = s.ground_y {
            for p in &mut self.particles {
                if p.inv_mass > 0.0 && p.pos.y < gy {
                    p.pos.y = gy;
                    // Friction: pull tangential position back toward prev.
                    let f = s.ground_friction.clamp(0.0, 1.0);
                    p.pos.x += (p.prev.x - p.pos.x) * f;
                    p.pos.z += (p.prev.z - p.pos.z) * f;
                }
            }
        }
        // Derive velocities from positions.
        for p in &mut self.particles {
            if p.inv_mass > 0.0 {
                p.vel = (p.pos - p.prev) * (1.0 / h);
            }
        }
    }

    /// Largest |distance - rest| over all constraints (metres).
    pub fn max_constraint_error(&self) -> f32 {
        self.constraints
            .iter()
            .map(|c| {
                ((self.particles[c.a].pos - self.particles[c.b].pos).length() - c.rest).abs()
            })
            .fold(0.0f32, f32::max)
    }

    pub fn all_finite(&self) -> bool {
        self.particles.iter().all(|p| p.pos.is_finite() && p.vel.is_finite())
    }
}
