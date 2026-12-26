//! Blade-element aerodynamics: per-surface lift/drag from angle of
//! attack.
//!
//! Frame convention (body frame): `chord_dir` points from trailing
//! edge to leading edge (forward for a wing), `normal_dir` points
//! away from the upper surface. The caller passes the velocity of
//! the air relative to the body (`air_velocity`); in still air that
//! is the negation of the body's velocity. Angle of attack is the
//! angle between the chord line and the body's velocity through the
//! air, positive when the velocity vector lies below the chord line.

use std::ops::{Add, Mul, Neg, Sub};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 0.0 };

    pub fn new(x: f32, y: f32, z: f32) -> Vec3 {
        Vec3 { x, y, z }
    }
    pub fn dot(self, o: Vec3) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    pub fn cross(self, o: Vec3) -> Vec3 {
        Vec3::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }
    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }
    /// Zero-safe normalisation: the zero vector maps to itself.
    pub fn normalized(self) -> Vec3 {
        let l = self.length();
        if l > 1e-12 {
            self * (1.0 / l)
        } else {
            Vec3::ZERO
        }
    }
}

impl Add for Vec3 {
    type Output = Vec3;
    fn add(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}
impl Sub for Vec3 {
    type Output = Vec3;
    fn sub(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}
impl Mul<f32> for Vec3 {
    type Output = Vec3;
    fn mul(self, s: f32) -> Vec3 {
        Vec3::new(self.x * s, self.y * s, self.z * s)
    }
}
impl Neg for Vec3 {
    type Output = Vec3;
    fn neg(self) -> Vec3 {
        Vec3::new(-self.x, -self.y, -self.z)
    }
}

/// One lifting surface (wing panel, tailplane, control surface...).
#[derive(Clone, Copy, Debug)]
pub struct AeroSurface {
    /// Planform area, m^2.
    pub area_m2: f32,
    /// Lift-curve slope, per radian.
    pub cl_alpha: f32,
    /// Lift coefficient at zero angle of attack (camber).
    pub cl0: f32,
    /// Parasite drag coefficient.
    pub cd0: f32,
    /// Induced-drag factor: CDi = induced_k * CL^2.
    pub induced_k: f32,
    /// Stall angle of attack, radians (positive side; mirrored).
    pub stall_aoa_rad: f32,
    /// Forward along the chord (trailing -> leading edge), body frame.
    pub chord_dir: Vec3,
    /// Away from the upper surface, body frame.
    pub normal_dir: Vec3,
    /// Aerodynamic centre relative to the body origin, metres.
    pub position: Vec3,
}

#[derive(Clone, Copy, Debug)]
pub struct AeroResult {
    /// Force in body frame, newtons.
    pub force: Vec3,
    /// Torque about the body origin, newton-metres.
    pub torque: Vec3,
    pub aoa_rad: f32,
    pub cl: f32,
    pub cd: f32,
    /// Dynamic pressure q = 0.5 * rho * v^2, pascals.
    pub dynamic_pressure: f32,
    pub stalled: bool,
}

impl AeroSurface {
    /// A generic light-aircraft wing: X forward, Y up.
    pub fn wing(area_m2: f32, position: Vec3) -> AeroSurface {
        AeroSurface {
            area_m2,
            cl_alpha: 5.0,
            cl0: 0.2,
            cd0: 0.02,
            induced_k: 0.045,
            stall_aoa_rad: 15.0_f32.to_radians(),
            chord_dir: Vec3::new(1.0, 0.0, 0.0),
            normal_dir: Vec3::new(0.0, 1.0, 0.0),
            position,
        }
    }

    /// Lift coefficient at an angle of attack, plus stall flag.
    /// Linear up to the stall angle, then CL falls off linearly
    /// with excess angle (a crude post-stall model).
    pub fn lift_coefficient(&self, aoa_rad: f32) -> (f32, bool) {
        if aoa_rad.abs() <= self.stall_aoa_rad {
            (self.cl0 + self.cl_alpha * aoa_rad, false)
        } else {
            let s = aoa_rad.signum();
            let cl_at_stall = self.cl0 + self.cl_alpha * self.stall_aoa_rad * s;
            let excess = aoa_rad.abs() - self.stall_aoa_rad;
            ((cl_at_stall - s * 1.8 * excess).clamp(-2.0, 2.0), true)
        }
    }

    /// Evaluate this surface for a given airflow.
    ///
    /// `air_velocity` is the velocity of the air relative to the
    /// body, in body frame (still air: negate body velocity).
    /// `air_density` in kg/m^3 (1.225 at sea level).
    pub fn evaluate(&self, air_velocity: Vec3, air_density: f32) -> AeroResult {
        let speed = air_velocity.length();
        let q = 0.5 * air_density * speed * speed;
        if speed < 1e-6 {
            return AeroResult {
                force: Vec3::ZERO,
                torque: Vec3::ZERO,
                aoa_rad: 0.0,
                cl: self.cl0,
                cd: self.cd0,
                dynamic_pressure: 0.0,
                stalled: false,
            };
        }
        let body_vel = -air_velocity;
        let chord = self.chord_dir.normalized();
        let normal = self.normal_dir.normalized();
        let aoa = (-body_vel.dot(normal)).atan2(body_vel.dot(chord));
        let (cl, stalled) = self.lift_coefficient(aoa);
        let mut cd = self.cd0 + self.induced_k * cl * cl;
        if stalled {
            // Separated-flow drag, faded in over ~0.2 rad past stall
            // so there is no discontinuity at the stall boundary.
            let fade = ((aoa.abs() - self.stall_aoa_rad) / 0.2).clamp(0.0, 1.0);
            cd += 1.2 * aoa.sin().powi(2) * fade;
        }
        let drag_dir = air_velocity.normalized();
        let lift_raw = normal - drag_dir * normal.dot(drag_dir);
        let lift_dir = if lift_raw.length() > 1e-6 {
            lift_raw.normalized()
        } else {
            normal
        };
        let force = (lift_dir * cl + drag_dir * cd) * (q * self.area_m2);
        AeroResult {
            force,
            torque: self.position.cross(force),
            aoa_rad: aoa,
            cl,
            cd,
            dynamic_pressure: q,
            stalled,
        }
    }
}

/// Sum several surfaces into one force/torque pair (body frame).
pub fn evaluate_all(
    surfaces: &[AeroSurface],
    air_velocity: Vec3,
    air_density: f32,
) -> (Vec3, Vec3) {
    let mut force = Vec3::ZERO;
    let mut torque = Vec3::ZERO;
    for s in surfaces {
        let r = s.evaluate(air_velocity, air_density);
        force = force + r.force;
        torque = torque + r.torque;
    }
    (force, torque)
}
