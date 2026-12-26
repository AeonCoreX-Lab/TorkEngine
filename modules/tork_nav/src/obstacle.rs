//! Dynamic obstacle shapes, rasterised into tiles on rebuild.

use crate::vec2::Vec2;

/// Handle to a dynamic obstacle. Ids are never reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ObstacleId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ObstacleShape {
    Circle { center: Vec2, radius: f32 },
    /// Axis-aligned rectangle, `min` inclusive to `max` exclusive
    /// in effect (cell centres inside `[min, max)` are blocked).
    Rect { min: Vec2, max: Vec2 },
}

impl ObstacleShape {
    pub fn circle(center: Vec2, radius: f32) -> Self {
        ObstacleShape::Circle {
            center,
            radius: radius.abs(),
        }
    }
    pub fn rect(min: Vec2, max: Vec2) -> Self {
        ObstacleShape::Rect {
            min: Vec2::new(min.x.min(max.x), min.y.min(max.y)),
            max: Vec2::new(min.x.max(max.x), min.y.max(max.y)),
        }
    }
    /// Does the shape cover this world point? (Cell rasterisation
    /// tests cell centres, so edges are accurate to half a cell.)
    pub fn contains(&self, p: Vec2) -> bool {
        match *self {
            ObstacleShape::Circle { center, radius } => p.distance(center) <= radius,
            ObstacleShape::Rect { min, max } => {
                p.x >= min.x && p.x < max.x && p.y >= min.y && p.y < max.y
            }
        }
    }
    /// World-space bounding box (min, max).
    pub fn bounds(&self) -> (Vec2, Vec2) {
        match *self {
            ObstacleShape::Circle { center, radius } => (
                Vec2::new(center.x - radius, center.y - radius),
                Vec2::new(center.x + radius, center.y + radius),
            ),
            ObstacleShape::Rect { min, max } => (min, max),
        }
    }
}
