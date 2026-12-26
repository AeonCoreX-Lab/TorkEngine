//! Gravity-modifier zones: spherical regions that scale gravity
//! (waterfall updraft basin, heavy-gravity training ground,
//! floating-island light gravity...). When zones overlap, the
//! strongest modifier — the one furthest from 1.0 — wins, so a
//! small intense zone inside a large mild one still reads.

use crate::vec3::Vec3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GravityZone {
    pub centre: Vec3,
    pub radius: f32,
    /// 1.0 = normal, 0.3 = floaty, 2.0 = heavy, negative = rises.
    pub gravity_scale: f32,
}

impl GravityZone {
    pub fn new(centre: Vec3, radius: f32, gravity_scale: f32) -> Self {
        GravityZone { centre, radius: radius.max(0.0), gravity_scale }
    }

    pub fn contains(&self, p: Vec3) -> bool {
        (p - self.centre).length() <= self.radius
    }
}

/// Effective gravity scale at `p`: 1.0 outside every zone.
pub fn gravity_scale_at(zones: &[GravityZone], p: Vec3) -> f32 {
    let mut best: Option<f32> = None;
    for zone in zones {
        if zone.contains(p) {
            let strength = (zone.gravity_scale - 1.0).abs();
            match best {
                Some(current) if (current - 1.0).abs() >= strength => {}
                _ => best = Some(zone.gravity_scale),
            }
        }
    }
    best.unwrap_or(1.0)
}
