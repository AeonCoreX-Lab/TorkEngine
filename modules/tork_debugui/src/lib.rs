//! tork_debugui — Dear ImGui / ImGuizmo-style in-engine debug overlay
//! for TorkEngine, own Rust implementation (CPU logic / draw-list
//! layer, zero dependencies).
//!
//! What is here:
//! - Immediate-mode UI core ([`Ui`]): windows (drag, resize, collapse),
//!   text, button, checkbox, slider, selectable, tree node / collapsing
//!   header, separator, progress bar, plot lines.
//! - Draw-list generation ([`DrawList`]): rect/text/line/polyline/
//!   triangle/circle primitives with a clip stack; off-clip primitives
//!   are culled on the CPU, the effective clip is stored per command
//!   for the renderer's scissor.
//! - Abstract input ([`InputState`]): mouse position/buttons/wheel and
//!   keyboard with derived click/press edges; the host feeds platform
//!   events in.
//! - ID stack ([`IdStack`]) with `##` / `###` label conventions.
//! - ECS inspector model ([`EcsSnapshot`]) and physics collider list
//!   model ([`PhysicsSnapshot`]) with draw functions; the host adapts
//!   its world into snapshot rows (no dependency on tork_ecs /
//!   tork_physics).
//! - Gizmo math ([`gizmo`]): translate/rotate/scale handles, ray
//!   picking against axis segments and rotation rings, drag solving,
//!   snapping, and draw-list emission through a view-projection matrix.
//! - Performance overlay ([`PerfOverlay`]): FPS / frame-ms / memory
//!   graphs from ring-buffer histories.
//!
//! Honest status: this is the CPU layer only. There is **no GPU
//! renderer backend, no font rasteriser and no platform input wiring**
//! yet — a backend must walk the [`DrawList`] and draw it (text uses a
//! fixed measure until a real font lands). See the README for the full
//! limits list and the queued wiring work.
//!
//! Licence note: Dear ImGui (https://github.com/ocornut/imgui) and
//! ImGuizmo (https://github.com/CedricGuillemet/ImGuizmo) are both MIT
//! licensed (verified 2026-12-26). This crate is an independent
//! implementation of the same *ideas*; no upstream code is copied or
//! vendored.

pub mod draw;
pub mod geometry;
pub mod gizmo;
pub mod id;
pub mod input;
pub mod inspector;
pub mod math3d;
pub mod overlay;
pub mod plot;
pub mod style;
pub mod ui;

pub use draw::{DrawCmd, DrawList, Primitive};
pub use geometry::{measure_text, Color, Rect, Vec2};
pub use gizmo::{
    angle_delta, axis_parameter, draw_gizmo, handle_segments, pick, pick_axis, pick_center,
    pick_ring, plane_angle, ray_segment_distance, ring_points, snap_value, snap_vec3, Axis,
    GizmoDrag, GizmoMode, GizmoSpace, HandleSegment, Ray, Snap, Transform,
};
pub use id::{hash_bytes, parse_label, Id, IdStack};
pub use input::{InputState, Key, MouseButton};
pub use inspector::{
    draw_ecs_inspector, draw_physics_colliders, ColliderFilter, ColliderKind, ColliderRow,
    ComponentRow, EcsSnapshot, EntityRow, FieldRow, PhysicsSnapshot,
};
pub use math3d::{Mat4, Quat, Vec3};
pub use overlay::{PerfOverlay, PerfStats};
pub use plot::{plot_points, FpsMeter, SeriesHistory};
pub use style::Style;
pub use ui::Ui;
