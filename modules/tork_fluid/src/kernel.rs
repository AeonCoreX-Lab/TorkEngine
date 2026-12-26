//! SPH smoothing kernels (standard published forms, own code).
//!
//! Density uses the poly6 kernel; its gradient for the PBF constraint
//! uses the spiky kernel gradient, whose magnitude does not vanish at
//! small separations (Macklin & Mueller, "Position Based Fluids",
//! SIGGRAPH 2013). Both have compact support radius `h`.

use crate::vec3::Vec3;
use std::f32::consts::PI;

#[derive(Clone, Copy, Debug)]
pub struct Kernel {
    pub h: f32,
    poly6: f32,
    spiky_grad: f32,
}

impl Kernel {
    pub fn new(h: f32) -> Self {
        assert!(h > 0.0 && h.is_finite());
        Self {
            h,
            // 315 / (64 pi h^9)
            poly6: 315.0 / (64.0 * PI * h.powi(9)),
            // -45 / (pi h^6)
            spiky_grad: -45.0 / (PI * h.powi(6)),
        }
    }

    /// Poly6 weight for squared distance `r2` (0 outside support).
    pub fn weight_r2(&self, r2: f32) -> f32 {
        let h2 = self.h * self.h;
        if r2 >= h2 {
            return 0.0;
        }
        let d = h2 - r2;
        self.poly6 * d * d * d
    }

    pub fn weight(&self, r: f32) -> f32 {
        self.weight_r2(r * r)
    }

    /// Spiky-kernel gradient w.r.t. the first particle's position,
    /// for separation `d = p_i - p_j`.
    pub fn grad(&self, d: Vec3) -> Vec3 {
        let r = d.length();
        if r <= 1e-9 || r >= self.h {
            return Vec3::ZERO;
        }
        let t = self.h - r;
        d * (self.spiky_grad * t * t / r)
    }

    /// Rest density of a perfect cubic lattice with the given particle
    /// spacing and mass, evaluated with this kernel at an interior
    /// particle. Using this as `rho0` makes the density constraint
    /// ~0 for a settled lattice by construction, instead of relying
    /// on the continuum value `mass / spacing^3` (which the discrete
    /// kernel sum only approximates).
    pub fn lattice_rest_density(&self, spacing: f32, mass: f32) -> f32 {
        let reach = (self.h / spacing).ceil() as i32;
        let mut rho = 0.0f32;
        for ix in -reach..=reach {
            for iy in -reach..=reach {
                for iz in -reach..=reach {
                    let d = Vec3::new(ix as f32, iy as f32, iz as f32) * spacing;
                    rho += mass * self.weight_r2(d.length_sq());
                }
            }
        }
        rho
    }
}
