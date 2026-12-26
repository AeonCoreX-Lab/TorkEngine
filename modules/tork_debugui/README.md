# tork_debugui — in-engine debug overlay (Rust)

Dear ImGui / ImGuizmo-style immediate-mode debug UI for TorkEngine,
own implementation, zero dependencies. This is the **CPU logic /
draw-list layer**: widgets are rebuilt every frame and emit a
renderer-agnostic draw list. There is no GPU backend in this crate
yet (see Honest limits).

## Licence note (verified 2026-12-26)

- **Dear ImGui** — MIT License, Copyright (c) 2014–2026 Omar Cornut.
  https://github.com/ocornut/imgui (see its `LICENSE.txt`).
- **ImGuizmo** — MIT License, Copyright (c) 2016–2026 Cedric
  Guillemet and contributors.
  https://github.com/CedricGuillemet/ImGuizmo (see its `LICENSE`).

This module reimplements the same *ideas* (immediate mode, ID stack,
draw data vs. backend split, transform gizmo handles) in
TorkEngine's own Rust types and style. **No upstream code is copied
or vendored**, so no upstream copyright notice needs to travel with
this crate; the citations above are for provenance.

## What's here

| Area | API |
|---|---|
| UI core | `Ui::begin_frame` / `end_frame`, `begin_window`/`end_window` (drag, resize, collapse), `text`, `button`, `checkbox`, `slider_f32`/`slider_i32`, `selectable`, `tree_node`/`collapsing_header`, `separator`, `progress_bar`, `same_line`, `indent`/`unindent` |
| Plots | `plot_lines` / `plot_history`, `SeriesHistory` ring buffer, `FpsMeter` (FPS + frame-ms histories) |
| Perf overlay | `PerfOverlay` window: FPS, frame-ms and memory graphs + draw-call/triangle/entity counters |
| Draw list | `DrawList` with filled/outlined rect, line, polyline, triangle, circle and text primitives; clip stack (intersected), CPU culling of fully-clipped primitives, effective clip stored per command for the backend scissor |
| Input | `InputState`: abstract mouse (pos/buttons/wheel) and keyboard (`Key` enum, text input) with derived click/release/press edges; host feeds platform events |
| Identity | `IdStack` (FNV-1a, scoped), `##` / `###` label conventions |
| ECS inspector | `EcsSnapshot` / `EntityRow` / `ComponentRow` / `FieldRow` model + `draw_ecs_inspector` (filter, select, component/field trees) |
| Physics list | `PhysicsSnapshot` / `ColliderRow` / `ColliderKind` model + `draw_physics_colliders` (sensor/static/dynamic filters, layer/mask, kind histogram) |
| Gizmo math | `GizmoMode` translate/rotate/scale, world/local space, `pick_axis` / `pick_ring` / `pick_center` ray picking, `GizmoDrag` drag solving, `Snap` (translation / rotation degrees / scale), `draw_gizmo` into the draw list through a view-projection `Mat4` |

The inspector models are plain snapshot rows: the host adapts its
`tork_ecs` / `tork_physics` world into rows each frame. This crate
deliberately does not depend on those modules.

## Usage

```rust
use tork_debugui::*;

let mut ui = Ui::new();
let mut god_mode = false;
let mut speed = 4.5f32;

// Per frame: feed input, build UI, hand the draw list to the renderer.
ui.input.set_mouse(mouse_pos, left_down, right_down, middle_down);
ui.begin_frame();
if ui.begin_window("Debug", Vec2::new(16.0, 16.0), Vec2::new(320.0, 240.0)) {
    ui.text("hello");
    if ui.button("Respawn") { /* ... */ }
    ui.checkbox("God mode", &mut god_mode);
    ui.slider_f32("Speed", &mut speed, 0.0, 10.0);
    if ui.tree_node("Advanced") {
        ui.text("secret option");
        ui.tree_pop();
    }
}
ui.end_window();
let draw_list = ui.end_frame(); // -> renderer backend (queued)
```

Gizmo:

```rust
let ray = Ray::new(camera_pos, ray_dir);
if let Some((axis, _)) = pick(&ray, &transform, GizmoMode::Translate, GizmoSpace::World, 1.5, 0.1) {
    let drag = GizmoDrag::begin(GizmoMode::Translate, axis, GizmoSpace::World, transform, &ray).unwrap();
    transform = drag.update(&current_ray, Snap::new(0.5, 15.0, 0.1));
}
```

Headless demo (builds one frame, prints the draw-list summary):

```sh
cargo run --example headless_demo
```

## Tests (30, all passing)

25 unit tests (geometry/clip culling, ID stack + label parsing, input
edges, plot history/FPS meter/normalisation, inspector filter +
histograms + layer interaction, gizmo picking/translate/rotate/scale
drag with snapping, local-space axes, projection) and 5 integration
tests driving full frames with synthetic mouse input (button
press/release semantics, checkbox + slider drag + tree persistence,
window drag/collapse, ECS selection click, full overlay + inspector +
physics + gizmo frame draw list).

```sh
cargo test
```

## Honest limits

- **No GPU render wiring yet** (queued): nothing draws pixels. A
  backend must walk `DrawList::cmds()`, set the per-command clip as
  scissor, and rasterise rects/lines/text. Until then this is a
  tested CPU layer, not a visible overlay.
- **No font**: text measurement is a fixed `0.5 × font_size` per
  character (`measure_text`). A real font backend must match or
  replace that measure, or layout will shift.
- **No platform input wiring**: the host must feed `InputState` from
  its windowing layer; `want_capture_mouse()` is provided so the game
  can skip clicks the overlay consumed.
- **No overlapping-window occlusion** for widget hit-testing: widgets
  test their own rect (and window clip) only, so a widget under
  another window can still receive clicks. Window z-order/focus is
  call order. Fix queued with the renderer wiring.
- No scrolling, no text-input widget (keyboard/text state is captured
  in `InputState` for it), no docking, no multi-viewport, no
  drag-and-drop, no colour picker. Inspector fields are read-only
  display; editing values is queued.
- Gizmo: single-axis handles only (no plane handles, no view cube,
  no bounds editing); rotation drag uses plane intersection, so
  dragging near edge-on to the ring plane is imprecise, as with most
  gizmo implementations.
- Layout is a simple vertical flow with `same_line`/`indent`; no
  columns/tables yet.
