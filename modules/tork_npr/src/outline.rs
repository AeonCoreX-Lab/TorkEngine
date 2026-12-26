//! Inverse-hull outlines: extrude vertices along their normals
//! (or a smoothed "outline normal" stored in a channel) and render
//! back faces in a flat colour. This module computes the extrusion
//! width, including the constant-screen-width variant so outlines
//! do not fatten/thin as the character moves toward the camera.

use crate::vec3::{clamp, finite, Vec3};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Outline {
    /// Base extrusion distance in world units (used as-is when
    /// `constant_screen_width` is off, and as the reference width
    /// at `reference_distance` when it is on).
    pub width: f32,
    pub constant_screen_width: bool,
    /// Distance at which `width` is exact in screen-width mode.
    pub reference_distance: f32,
    /// Clamp so a close-up does not explode and a distant character
    /// does not vanish entirely.
    pub min_width: f32,
    pub max_width: f32,
    /// Push the hull slightly away from the camera along view Z to
    /// reduce z-fighting where the hull grazes the body. World units.
    pub depth_offset: f32,
}
impl Default for Outline {
    fn default() -> Self {
        Self {
            width: 0.01,
            constant_screen_width: true,
            reference_distance: 3.0,
            min_width: 0.002,
            max_width: 0.05,
            depth_offset: 0.0,
        }
    }
}

impl Outline {
    /// World-space extrusion width for a vertex `distance` from camera.
    pub fn width_at(&self, distance: f32) -> f32 {
        let base = finite(self.width).max(0.0);
        let w = if self.constant_screen_width {
            let reference = finite(self.reference_distance).max(1e-3);
            base * (finite(distance).max(0.0) / reference)
        } else {
            base
        };
        clamp(w, finite(self.min_width).max(0.0), finite(self.max_width).max(0.0))
    }

    /// Width in world units that covers `pixels` screen pixels at
    /// `distance`, for a viewport `viewport_height_px` tall and
    /// vertical field of view `fov_y_radians`.
    pub fn width_for_pixels(pixels: f32, distance: f32, viewport_height_px: f32, fov_y_radians: f32) -> f32 {
        let viewport = finite(viewport_height_px).max(1.0);
        let half_fov = clamp(fov_y_radians, 0.01, 3.0) * 0.5;
        let world_height = 2.0 * finite(distance).max(0.0) * half_fov.tan();
        finite(pixels).max(0.0) / viewport * world_height
    }

    /// Extruded hull vertex. `outline_normal` should be the smoothed
    /// normal (averaged at hard edges) or the hull splits at seams;
    /// this function only applies the offset.
    pub fn extrude(&self, position: Vec3, outline_normal: Vec3, camera_pos: Vec3) -> Vec3 {
        let distance = position.add(camera_pos.scale(-1.0)).length();
        let n = outline_normal.normalize_or(Vec3::new(0.0, 1.0, 0.0));
        let mut p = position.add(n.scale(self.width_at(distance)));
        if self.depth_offset != 0.0 {
            let away = position.add(camera_pos.scale(-1.0)).normalize_or(Vec3::new(0.0, 0.0, 1.0));
            p = p.add(away.scale(finite(self.depth_offset)));
        }
        p
    }
}
