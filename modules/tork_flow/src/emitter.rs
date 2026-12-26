//! Density/heat/velocity emitters (box or sphere region).

use crate::math::Vec3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EmitterShape {
    /// World-space axis-aligned box.
    Box { min: Vec3, max: Vec3 },
    Sphere { center: Vec3, radius: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Emitter {
    pub shape: EmitterShape,
    /// Density added per second inside the region.
    pub density_rate: f32,
    /// Excess temperature added per second inside the region.
    pub heat_rate: f32,
    /// When set, velocity inside the region is driven to this value
    /// (injection velocity, e.g. an upward jet).
    pub velocity: Option<Vec3>,
    pub enabled: bool,
}

impl Emitter {
    pub fn box_region(min: Vec3, max: Vec3, density_rate: f32, heat_rate: f32) -> Self {
        Self {
            shape: EmitterShape::Box { min, max },
            density_rate,
            heat_rate,
            velocity: None,
            enabled: true,
        }
    }

    pub fn sphere(center: Vec3, radius: f32, density_rate: f32, heat_rate: f32) -> Self {
        Self {
            shape: EmitterShape::Sphere { center, radius },
            density_rate,
            heat_rate,
            velocity: None,
            enabled: true,
        }
    }

    pub fn with_velocity(mut self, velocity: Vec3) -> Self {
        self.velocity = Some(velocity);
        self
    }

    pub fn contains(&self, point: Vec3) -> bool {
        match self.shape {
            EmitterShape::Box { min, max } => {
                point.x >= min.x
                    && point.x <= max.x
                    && point.y >= min.y
                    && point.y <= max.y
                    && point.z >= min.z
                    && point.z <= max.z
            }
            EmitterShape::Sphere { center, radius } => (point - center).length() <= radius,
        }
    }
}
