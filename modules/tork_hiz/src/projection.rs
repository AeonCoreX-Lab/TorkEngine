//! AABB screen projection and the conservative occlusion test.
//!
//! Clip space follows Godot's RenderingDevice (Vulkan): NDC x/y in
//! `[-1, 1]` with +y up, NDC z in `[0, 1]` with 0 at the near plane.
//! Screen rectangles are in pixels with the origin at the top-left,
//! matching framebuffer coordinates.

use crate::pyramid::DepthPyramid;

/// Minimal 3D vector (world space).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Vec3 = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    pub fn new(x: f32, y: f32, z: f32) -> Vec3 {
        Vec3 { x, y, z }
    }
    fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
}

/// Axis-aligned bounding box in world space. `min <= max` per axis
/// is the caller's contract; inverted boxes project conservatively
/// (all 8 corners are used, so the rectangle still covers them).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Aabb {
    pub fn new(min: Vec3, max: Vec3) -> Aabb {
        Aabb { min, max }
    }
    /// The 8 corners.
    pub fn corners(&self) -> [Vec3; 8] {
        let (a, b) = (self.min, self.max);
        [
            Vec3::new(a.x, a.y, a.z),
            Vec3::new(b.x, a.y, a.z),
            Vec3::new(a.x, b.y, a.z),
            Vec3::new(b.x, b.y, a.z),
            Vec3::new(a.x, a.y, b.z),
            Vec3::new(b.x, a.y, b.z),
            Vec3::new(a.x, b.y, b.z),
            Vec3::new(b.x, b.y, b.z),
        ]
    }
}

/// Column-major 4x4 matrix, the layout Godot/Vulkan use for
/// view-projection uniforms: `m[col * 4 + row]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mat4 {
    pub m: [f32; 16],
}

impl Mat4 {
    pub const IDENTITY: Mat4 = Mat4 {
        m: [
            1.0, 0.0, 0.0, 0.0, //
            0.0, 1.0, 0.0, 0.0, //
            0.0, 0.0, 1.0, 0.0, //
            0.0, 0.0, 0.0, 1.0,
        ],
    };

    /// Transform a point, returning clip-space `(x, y, z, w)`.
    pub fn transform_point(&self, p: Vec3) -> (f32, f32, f32, f32) {
        let m = &self.m;
        (
            m[0] * p.x + m[4] * p.y + m[8] * p.z + m[12],
            m[1] * p.x + m[5] * p.y + m[9] * p.z + m[13],
            m[2] * p.x + m[6] * p.y + m[10] * p.z + m[14],
            m[3] * p.x + m[7] * p.y + m[11] * p.z + m[15],
        )
    }

    /// Vulkan-style perspective projection for a camera looking down
    /// -Z in view space (Godot convention), NDC z in `[0, 1]`.
    /// `fov_y_radians` is the vertical field of view. Returns `None`
    /// for degenerate parameters instead of producing NaNs.
    pub fn perspective_vulkan(
        fov_y_radians: f32,
        aspect: f32,
        near: f32,
        far: f32,
    ) -> Option<Mat4> {
        if !fov_y_radians.is_finite()
            || fov_y_radians <= 0.0
            || fov_y_radians >= std::f32::consts::PI
            || !aspect.is_finite()
            || aspect <= 0.0
            || !near.is_finite()
            || near <= 0.0
            || !far.is_finite()
            || far <= near
        {
            return None;
        }
        let f = 1.0 / (fov_y_radians * 0.5).tan();
        let mut m = [0.0f32; 16];
        m[0] = f / aspect;
        // NDC +y up, matching project_aabb; the Vulkan framebuffer
        // y-flip is applied by the viewport, not baked in here.
        m[5] = f;
        m[10] = far / (near - far);
        m[11] = -1.0;
        m[14] = (far * near) / (near - far);
        Some(Mat4 { m })
    }
}

/// Conservative screen-space rectangle for an AABB, in pixels,
/// clamped to the viewport. Depths are NDC z in `[0, 1]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenRect {
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
    /// Nearest (smallest) corner depth — the value the occlusion
    /// test compares against the pyramid.
    pub nearest_depth: f32,
    pub farthest_depth: f32,
}

impl ScreenRect {
    pub fn width(&self) -> f32 {
        (self.max_x - self.min_x).max(0.0)
    }
    pub fn height(&self) -> f32 {
        (self.max_y - self.min_y).max(0.0)
    }
    pub fn is_empty(&self) -> bool {
        self.width() <= 0.0 || self.height() <= 0.0
    }
}

/// Outcome of projecting an AABB.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Projection {
    /// At least one corner is behind the camera or on the near
    /// plane (clip w <= 0), or the input was non-finite. The box
    /// cannot be culled by Hi-Z; treat it as visible.
    BehindCamera,
    /// Fully outside the viewport. Frustum culling territory — the
    /// caller may drop it, but Hi-Z did not decide that.
    OffScreen,
    /// On screen (possibly partially); test against the pyramid.
    Rect(ScreenRect),
}

/// Project a world-space AABB through `view_proj` into a viewport of
/// `viewport` pixels. Conservative: the rectangle covers all 8
/// projected corners.
pub fn project_aabb(aabb: &Aabb, view_proj: &Mat4, viewport: (u32, u32)) -> Projection {
    if viewport.0 == 0 || viewport.1 == 0 || !aabb.min.is_finite() || !aabb.max.is_finite() {
        return Projection::BehindCamera;
    }
    let (vw, vh) = (viewport.0 as f32, viewport.1 as f32);
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut nearest = f32::INFINITY;
    let mut farthest = f32::NEG_INFINITY;
    for corner in aabb.corners() {
        let (cx, cy, cz, cw) = view_proj.transform_point(corner);
        if !cw.is_finite() || cw <= 1e-6 {
            // Corner behind/on the near plane: the projected rect
            // would explode or flip. Never cull such a box.
            return Projection::BehindCamera;
        }
        let ndc_x = cx / cw;
        let ndc_y = cy / cw;
        let ndc_z = cz / cw;
        if !ndc_x.is_finite() || !ndc_y.is_finite() || !ndc_z.is_finite() {
            return Projection::BehindCamera;
        }
        // NDC +y up -> pixel y down from the top-left origin.
        let px = (ndc_x * 0.5 + 0.5) * vw;
        let py = (0.5 - ndc_y * 0.5) * vh;
        min_x = min_x.min(px);
        max_x = max_x.max(px);
        min_y = min_y.min(py);
        max_y = max_y.max(py);
        nearest = nearest.min(ndc_z);
        farthest = farthest.max(ndc_z);
    }
    if max_x < 0.0 || max_y < 0.0 || min_x > vw || min_y > vh {
        return Projection::OffScreen;
    }
    Projection::Rect(ScreenRect {
        min_x: min_x.clamp(0.0, vw),
        min_y: min_y.clamp(0.0, vh),
        max_x: max_x.clamp(0.0, vw),
        max_y: max_y.clamp(0.0, vh),
        nearest_depth: nearest.clamp(0.0, 1.0),
        farthest_depth: farthest.clamp(0.0, 1.0),
    })
}

/// Conservative occlusion test: `true` only if the rectangle's
/// nearest depth is strictly farther than the farthest occluder
/// depth anywhere under its footprint (plus `bias`, which guards
/// against self-occlusion acne; negative bias is treated as 0).
///
/// An empty rectangle or non-finite nearest depth is never occluded.
pub fn is_occluded(pyramid: &DepthPyramid, rect: &ScreenRect, bias: f32) -> bool {
    is_occluded_capped(pyramid, rect, bias, u32::MAX)
}

/// [`is_occluded`] with a cap on the sampled pyramid level (tier
/// gating: a tier that only builds the first N levels must not
/// sample deeper). The footprint scan widens at the capped level
/// instead, which stays conservative — it can only find a
/// farther occluder texel, never miss one.
pub fn is_occluded_capped(
    pyramid: &DepthPyramid,
    rect: &ScreenRect,
    bias: f32,
    max_level: u32,
) -> bool {
    if rect.is_empty() || !rect.nearest_depth.is_finite() {
        return false;
    }
    let (bw, bh) = pyramid.base_size();
    let uv_min = (rect.min_x / bw as f32, rect.min_y / bh as f32);
    let uv_max = (rect.max_x / bw as f32, rect.max_y / bh as f32);
    let footprint = rect.width().max(rect.height());
    let mip = pyramid.mip_for_footprint(footprint).min(max_level);
    let occluder_max = pyramid.footprint_max(uv_min, uv_max, mip);
    let bias = if bias.is_finite() { bias.max(0.0) } else { 0.0 };
    rect.nearest_depth > occluder_max + bias
}
