//! Transform gizmo math in the ImGuizmo tradition, own implementation:
//! translate/rotate/scale handles, ray picking against axis segments
//! and rotation rings, drag solving, and snapping. Rendering is just
//! draw-list lines projected through a view-projection matrix, so the
//! whole thing is testable on the CPU without a GPU.

use crate::draw::DrawList;
use crate::geometry::{Color, Rect, Vec2};
use crate::math3d::{Mat4, Quat, Vec3};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    pub const ALL: [Axis; 3] = [Axis::X, Axis::Y, Axis::Z];
    pub fn index(self) -> usize {
        match self {
            Axis::X => 0,
            Axis::Y => 1,
            Axis::Z => 2,
        }
    }
    pub fn unit(self) -> Vec3 {
        match self {
            Axis::X => Vec3::X,
            Axis::Y => Vec3::Y,
            Axis::Z => Vec3::Z,
        }
    }
    pub fn color(self) -> Color {
        match self {
            Axis::X => Color::rgb(230, 80, 80),
            Axis::Y => Color::rgb(90, 210, 110),
            Axis::Z => Color::rgb(90, 140, 255),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Axis::X => "X",
            Axis::Y => "Y",
            Axis::Z => "Z",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GizmoMode {
    Translate,
    Rotate,
    Scale,
}

/// Whether handles align to world axes or the object's local rotation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GizmoSpace {
    World,
    Local,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Default for Transform {
    fn default() -> Self {
        Transform { position: Vec3::ZERO, rotation: Quat::IDENTITY, scale: Vec3::ONE }
    }
}

impl Transform {
    pub fn axes(&self, space: GizmoSpace) -> [Vec3; 3] {
        match space {
            GizmoSpace::World => [Vec3::X, Vec3::Y, Vec3::Z],
            GizmoSpace::Local => self.rotation.axes(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ray {
    pub origin: Vec3,
    /// Always normalised by `Ray::new`.
    pub dir: Vec3,
}

impl Ray {
    pub fn new(origin: Vec3, dir: Vec3) -> Ray {
        Ray { origin, dir: dir.normalized() }
    }
    pub fn at(&self, t: f32) -> Vec3 {
        self.origin + self.dir * t
    }
}

/// Snap increments; a step <= 0 disables snapping for that channel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snap {
    pub translation: f32,
    pub rotation_deg: f32,
    pub scale: f32,
}

impl Default for Snap {
    fn default() -> Self {
        Snap { translation: 0.0, rotation_deg: 0.0, scale: 0.0 }
    }
}

impl Snap {
    pub fn new(translation: f32, rotation_deg: f32, scale: f32) -> Snap {
        Snap { translation, rotation_deg, scale }
    }
}

pub fn snap_value(value: f32, step: f32) -> f32 {
    if step > 0.0 && value.is_finite() {
        (value / step).round() * step
    } else {
        value
    }
}

pub fn snap_vec3(value: Vec3, step: f32) -> Vec3 {
    Vec3::new(
        snap_value(value.x, step),
        snap_value(value.y, step),
        snap_value(value.z, step),
    )
}

/// One straight handle (translate arrow shaft / scale arm).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HandleSegment {
    pub axis: Axis,
    pub from: Vec3,
    pub to: Vec3,
}

pub fn handle_segments(transform: &Transform, space: GizmoSpace, size: f32) -> Vec<HandleSegment> {
    let axes = transform.axes(space);
    Axis::ALL
        .iter()
        .map(|&axis| HandleSegment {
            axis,
            from: transform.position,
            to: transform.position + axes[axis.index()] * size,
        })
        .collect()
}

/// Points around a rotation ring for `axis` (ring lies in the plane
/// perpendicular to the axis). `segments` is clamped to at least 8.
pub fn ring_points(
    transform: &Transform,
    space: GizmoSpace,
    axis: Axis,
    radius: f32,
    segments: usize,
) -> Vec<Vec3> {
    let axes = transform.axes(space);
    let (u, v) = match axis {
        Axis::X => (axes[1], axes[2]),
        Axis::Y => (axes[2], axes[0]),
        Axis::Z => (axes[0], axes[1]),
    };
    let segments = segments.max(8);
    (0..=segments)
        .map(|i| {
            let a = i as f32 / segments as f32 * std::f32::consts::TAU;
            transform.position + (u * a.cos() + v * a.sin()) * radius
        })
        .collect()
}

/// Shortest distance between a ray and a segment, plus the parameter
/// along the segment (0..=1) of the closest point. Classic
/// segment-segment closest point with the ray treated as a long segment
/// starting at its origin (behind-origin points clamp to the origin).
pub fn ray_segment_distance(ray: &Ray, a: Vec3, b: Vec3) -> (f32, f32) {
    let u = ray.dir;
    let v = b - a;
    let w0 = ray.origin - a;
    let (aa, bb, cc) = (u.dot(u), u.dot(v), v.dot(v));
    let (d, e) = (u.dot(w0), v.dot(w0));
    let denom = aa * cc - bb * bb;
    let (mut s, mut t) = if denom.abs() > f32::EPSILON {
        ((bb * e - cc * d) / denom, (aa * e - bb * d) / denom)
    } else {
        (0.0, if cc > f32::EPSILON { e / cc } else { 0.0 })
    };
    if s < 0.0 {
        t = if cc > f32::EPSILON { e / cc } else { 0.0 };
    }
    t = t.clamp(0.0, 1.0);
    // Re-solve ray parameter for the clamped segment point.
    let seg_point = a + v * t;
    s = (seg_point - ray.origin).dot(u).max(0.0);
    let ray_point = ray.at(s);
    ((ray_point - seg_point).length(), t)
}

/// Pick the nearest translate/scale axis handle within `threshold`
/// world units of the ray. Returns the axis and the distance.
pub fn pick_axis(
    ray: &Ray,
    transform: &Transform,
    space: GizmoSpace,
    size: f32,
    threshold: f32,
) -> Option<(Axis, f32)> {
    let mut best: Option<(Axis, f32)> = None;
    for seg in handle_segments(transform, space, size) {
        // Skip the inner stub so the centre stays clickable for uniform ops.
        let from = seg.from + (seg.to - seg.from) * 0.15;
        let (dist, _) = ray_segment_distance(ray, from, seg.to);
        if dist <= threshold && best.map_or(true, |(_, bd)| dist < bd) {
            best = Some((seg.axis, dist));
        }
    }
    best
}

/// Pick the nearest rotation ring within `threshold` of the ray.
pub fn pick_ring(
    ray: &Ray,
    transform: &Transform,
    space: GizmoSpace,
    radius: f32,
    threshold: f32,
) -> Option<(Axis, f32)> {
    let mut best: Option<(Axis, f32)> = None;
    for axis in Axis::ALL {
        let points = ring_points(transform, space, axis, radius, 48);
        for pair in points.windows(2) {
            let (dist, _) = ray_segment_distance(ray, pair[0], pair[1]);
            if dist <= threshold && best.map_or(true, |(_, bd)| dist < bd) {
                best = Some((axis, dist));
            }
        }
    }
    best
}

/// Pick whichever handle the current mode uses.
pub fn pick(
    ray: &Ray,
    transform: &Transform,
    mode: GizmoMode,
    space: GizmoSpace,
    size: f32,
    threshold: f32,
) -> Option<(Axis, f32)> {
    match mode {
        GizmoMode::Translate | GizmoMode::Scale => pick_axis(ray, transform, space, size, threshold),
        GizmoMode::Rotate => pick_ring(ray, transform, space, size, threshold),
    }
}

/// Centre handle (uniform scale / free move): ray vs sphere.
pub fn pick_center(ray: &Ray, center: Vec3, radius: f32) -> bool {
    let oc = center - ray.origin;
    let t = oc.dot(ray.dir);
    if t < 0.0 {
        return oc.length() <= radius;
    }
    (ray.at(t) - center).length() <= radius
}

/// Parameter `t` of the point on the axis line (`center + axis_dir * t`)
/// closest to the ray. `None` when ray and axis are near-parallel.
pub fn axis_parameter(ray: &Ray, center: Vec3, axis_dir: Vec3) -> Option<f32> {
    let axis = axis_dir.normalized();
    let w0 = center - ray.origin;
    let b = ray.dir.dot(axis);
    let denom = 1.0 - b * b;
    if denom.abs() < 1e-6 {
        return None;
    }
    let d = ray.dir.dot(w0);
    let e = axis.dot(w0);
    Some((b * d - e) / denom)
}

/// Angle (radians, signed around `axis_dir`) of the ray's intersection
/// with the plane through `center` perpendicular to `axis_dir`,
/// measured from `reference_dir`. `None` when the ray misses the plane.
pub fn plane_angle(ray: &Ray, center: Vec3, axis_dir: Vec3, reference_dir: Vec3) -> Option<f32> {
    let axis = axis_dir.normalized();
    let denom = ray.dir.dot(axis);
    if denom.abs() < 1e-6 {
        return None;
    }
    let t = (center - ray.origin).dot(axis) / denom;
    if t < 0.0 {
        return None;
    }
    let hit = ray.at(t) - center;
    if hit.length() < f32::EPSILON {
        return None;
    }
    let reference = reference_dir.normalized();
    let tangent = axis.cross(reference);
    Some(hit.dot(tangent).atan2(hit.dot(reference)))
}

/// Shortest signed angle difference, wrapped to [-PI, PI].
pub fn angle_delta(from: f32, to: f32) -> f32 {
    let mut d = (to - from) % std::f32::consts::TAU;
    if d > std::f32::consts::PI {
        d -= std::f32::consts::TAU;
    } else if d < -std::f32::consts::PI {
        d += std::f32::consts::TAU;
    }
    d
}

/// An in-progress gizmo drag. Create on mouse-down over a handle, feed
/// the current ray each frame, get the new transform back. The start
/// transform is captured so snapping is absolute, not accumulative.
#[derive(Clone, Debug)]
pub struct GizmoDrag {
    pub mode: GizmoMode,
    pub axis: Axis,
    pub space: GizmoSpace,
    start: Transform,
    axis_dir: Vec3,
    reference_dir: Vec3,
    start_param: f32,
    start_angle: f32,
}

impl GizmoDrag {
    pub fn begin(
        mode: GizmoMode,
        axis: Axis,
        space: GizmoSpace,
        transform: Transform,
        ray: &Ray,
    ) -> Option<GizmoDrag> {
        let axes = transform.axes(space);
        let axis_dir = axes[axis.index()];
        let reference_dir = axes[(axis.index() + 1) % 3];
        let start_param = axis_parameter(ray, transform.position, axis_dir).unwrap_or(0.0);
        let start_angle =
            plane_angle(ray, transform.position, axis_dir, reference_dir).unwrap_or(0.0);
        Some(GizmoDrag {
            mode,
            axis,
            space,
            start: transform,
            axis_dir,
            reference_dir,
            start_param,
            start_angle,
        })
    }

    pub fn start_transform(&self) -> Transform {
        self.start
    }

    /// Current transform for the drag ray. Falls back to the start
    /// transform when the ray cannot be solved (parallel etc.).
    pub fn update(&self, ray: &Ray, snap: Snap) -> Transform {
        let mut out = self.start;
        match self.mode {
            GizmoMode::Translate => {
                if let Some(param) = axis_parameter(ray, self.start.position, self.axis_dir) {
                    let delta = snap_value(param - self.start_param, snap.translation);
                    out.position = self.start.position + self.axis_dir * delta;
                }
            }
            GizmoMode::Rotate => {
                if let Some(angle) =
                    plane_angle(ray, self.start.position, self.axis_dir, self.reference_dir)
                {
                    let mut delta = angle_delta(self.start_angle, angle);
                    if snap.rotation_deg > 0.0 {
                        delta = snap_value(delta.to_degrees(), snap.rotation_deg).to_radians();
                    }
                    let q = Quat::from_axis_angle(self.axis_dir, delta);
                    out.rotation = q.mul_quat(self.start.rotation);
                }
            }
            GizmoMode::Scale => {
                if let Some(param) = axis_parameter(ray, self.start.position, self.axis_dir) {
                    // Ratio of handle distances; guard the degenerate start.
                    let raw = if self.start_param.abs() > 1e-4 {
                        param / self.start_param
                    } else {
                        1.0
                    };
                    let factor = snap_value(raw, snap.scale).max(0.01);
                    let idx = self.axis.index();
                    let base = self.start.scale.component(idx);
                    out.scale = self.start.scale.with_component(idx, (base * factor).max(0.001));
                }
            }
        }
        out
    }
}

/// Emit gizmo handles into a draw list, projected through `view_proj`.
/// `hovered` axis is drawn thicker/brighter. Handles behind the camera
/// are skipped segment by segment.
pub fn draw_gizmo(
    draw: &mut DrawList,
    transform: &Transform,
    mode: GizmoMode,
    space: GizmoSpace,
    size: f32,
    view_proj: Mat4,
    viewport: Rect,
    hovered: Option<Axis>,
) {
    let project = |p: Vec3| view_proj.project(p, viewport);
    // Centre dot.
    if let Some(c) = project(transform.position) {
        draw.circle_filled(c, 4.0, Color::WHITE);
    }
    match mode {
        GizmoMode::Translate | GizmoMode::Scale => {
            for seg in handle_segments(transform, space, size) {
                let (Some(a), Some(b)) = (project(seg.from), project(seg.to)) else {
                    continue;
                };
                let is_hovered = hovered == Some(seg.axis);
                let color = if is_hovered {
                    seg.axis.color().lerp(Color::WHITE, 0.45)
                } else {
                    seg.axis.color()
                };
                draw.line(a, b, color, if is_hovered { 3.5 } else { 2.0 });
                if mode == GizmoMode::Translate {
                    // Arrowhead: two short lines back from the tip.
                    let dir = b - a;
                    let len = dir.length().max(1e-4);
                    let dir = dir * (1.0 / len);
                    let perp = Vec2::new(-dir.y, dir.x);
                    let head = 12.0;
                    draw.line(b, b - dir * head + perp * (head * 0.4), color, 2.0);
                    draw.line(b, b - dir * head - perp * (head * 0.4), color, 2.0);
                } else {
                    // Scale handle: small square at the tip.
                    let half = if is_hovered { 6.0 } else { 5.0 };
                    draw.filled_rect(
                        Rect::from_pos_size(b - Vec2::new(half, half), Vec2::new(half * 2.0, half * 2.0)),
                        color,
                        1.0,
                    );
                }
            }
        }
        GizmoMode::Rotate => {
            for axis in Axis::ALL {
                let points: Vec<Vec2> = ring_points(transform, space, axis, size, 64)
                    .iter()
                    .filter_map(|p| project(*p))
                    .collect();
                let is_hovered = hovered == Some(axis);
                let color = if is_hovered {
                    axis.color().lerp(Color::WHITE, 0.45)
                } else {
                    axis.color()
                };
                draw.polyline(points, color, if is_hovered { 3.0 } else { 1.5 }, false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn snap_rounds_to_step() {
        assert_eq!(snap_value(1.24, 0.5), 1.0);
        assert_eq!(snap_value(1.26, 0.5), 1.5);
        assert_eq!(snap_value(1.26, 0.0), 1.26);
        assert_eq!(snap_vec3(Vec3::new(0.4, 0.6, -0.6), 0.5), Vec3::new(0.5, 0.5, -0.5));
    }

    #[test]
    fn pick_axis_hits_nearest_handle() {
        let t = Transform::default();
        // Ray from +Z looking at a point on the X handle.
        let ray = Ray::new(Vec3::new(0.8, 0.02, 5.0), Vec3::new(0.0, 0.0, -1.0));
        let (axis, dist) = pick_axis(&ray, &t, GizmoSpace::World, 1.0, 0.1).unwrap();
        assert_eq!(axis, Axis::X);
        assert!(dist < 0.05);
        // Far away: nothing picked.
        let miss = Ray::new(Vec3::new(3.0, 3.0, 5.0), Vec3::new(0.0, 0.0, -1.0));
        assert!(pick_axis(&miss, &t, GizmoSpace::World, 1.0, 0.1).is_none());
        assert!(pick_center(&Ray::new(Vec3::new(0.0, 0.0, 5.0), Vec3::new(0.0, 0.0, -1.0)), Vec3::ZERO, 0.1));
    }

    #[test]
    fn pick_ring_and_rotate_drag() {
        let t = Transform::default();
        // Point on the Z ring (XY plane) at angle 0: (1, 0, 0).
        let ray = Ray::new(Vec3::new(1.0, 0.0, 5.0), Vec3::new(0.0, 0.0, -1.0));
        let (axis, _) = pick_ring(&ray, &t, GizmoSpace::World, 1.0, 0.1).unwrap();
        assert_eq!(axis, Axis::Z);
        // Drag from angle 0 to 90 degrees about Z.
        let drag = GizmoDrag::begin(GizmoMode::Rotate, Axis::Z, GizmoSpace::World, t, &ray).unwrap();
        let ray2 = Ray::new(Vec3::new(0.0, 1.0, 5.0), Vec3::new(0.0, 0.0, -1.0));
        let out = drag.update(&ray2, Snap::default());
        let rotated = out.rotation.rotate(Vec3::X);
        assert!(rotated.x.abs() < 1e-4 && approx(rotated.y, 1.0));
        // With 45-degree snap, a 50-degree drag lands on 45.
        let a = 50f32.to_radians();
        let ray3 = Ray::new(Vec3::new(a.cos(), a.sin(), 5.0), Vec3::new(0.0, 0.0, -1.0));
        let snapped = drag.update(&ray3, Snap::new(0.0, 45.0, 0.0));
        let v = snapped.rotation.rotate(Vec3::X);
        assert!(approx(v.x, 45f32.to_radians().cos()));
    }

    #[test]
    fn translate_drag_with_snap() {
        let t = Transform::default();
        let ray = Ray::new(Vec3::new(0.5, 0.0, 5.0), Vec3::new(0.0, 0.0, -1.0));
        let drag = GizmoDrag::begin(GizmoMode::Translate, Axis::X, GizmoSpace::World, t, &ray).unwrap();
        let ray2 = Ray::new(Vec3::new(1.8, 0.0, 5.0), Vec3::new(0.0, 0.0, -1.0));
        let out = drag.update(&ray2, Snap::default());
        assert!(approx(out.position.x, 1.3));
        let snapped = drag.update(&ray2, Snap::new(0.5, 0.0, 0.0));
        assert!(approx(snapped.position.x, 1.5));
        assert_eq!(snapped.position.y, 0.0);
    }

    #[test]
    fn scale_drag_doubles_axis() {
        let t = Transform::default();
        let ray = Ray::new(Vec3::new(0.5, 0.0, 5.0), Vec3::new(0.0, 0.0, -1.0));
        let drag = GizmoDrag::begin(GizmoMode::Scale, Axis::X, GizmoSpace::World, t, &ray).unwrap();
        let ray2 = Ray::new(Vec3::new(1.0, 0.0, 5.0), Vec3::new(0.0, 0.0, -1.0));
        let out = drag.update(&ray2, Snap::default());
        assert!(approx(out.scale.x, 2.0));
        assert_eq!(out.scale.y, 1.0);
    }

    #[test]
    fn local_space_axes_follow_rotation() {
        let mut t = Transform::default();
        t.rotation = Quat::from_axis_angle(Vec3::Z, std::f32::consts::FRAC_PI_2);
        let segs = handle_segments(&t, GizmoSpace::Local, 2.0);
        // Local X now points along world Y.
        assert!(segs[0].to.x.abs() < 1e-4 && approx(segs[0].to.y, 2.0));
        let world = handle_segments(&t, GizmoSpace::World, 2.0);
        assert!(approx(world[0].to.x, 2.0));
    }

    #[test]
    fn draw_gizmo_emits_lines_and_rings() {
        let vp = Rect::from_pos_size(Vec2::ZERO, Vec2::new(800.0, 600.0));
        let view = Mat4::look_at(Vec3::new(0.0, 0.0, 5.0), Vec3::ZERO, Vec3::Y);
        let proj = Mat4::perspective(1.0, 800.0 / 600.0, 0.1, 100.0);
        let mut dl = DrawList::new(Vec2::new(800.0, 600.0));
        draw_gizmo(&mut dl, &Transform::default(), GizmoMode::Translate, GizmoSpace::World, 1.0, proj.mul_mat(view), vp, Some(Axis::X));
        assert!(dl.count_kind("line") >= 3);
        let mut dl2 = DrawList::new(Vec2::new(800.0, 600.0));
        draw_gizmo(&mut dl2, &Transform::default(), GizmoMode::Rotate, GizmoSpace::World, 1.0, proj.mul_mat(view), vp, None);
        assert_eq!(dl2.count_kind("polyline"), 3);
    }
}
