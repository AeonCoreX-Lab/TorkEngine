//! Headless demo: builds one debug-overlay frame with no window/GPU and
//! prints the generated draw list summary. This is exactly what a
//! renderer backend would consume.
//!
//! Run: cargo run --example headless_demo

use tork_debugui::*;

fn main() {
    let mut ui = Ui::new();
    let mut overlay = PerfOverlay::new(240);
    for i in 0..120 {
        overlay.push_frame(1.0 / 60.0, 240.0 + (i % 20) as f32);
    }
    let ecs = EcsSnapshot {
        entities: vec![
            EntityRow::new(
                1,
                "Player",
                vec![
                    ComponentRow::new("Transform", vec![FieldRow::new("pos", "(0, 1, 0)")]),
                    ComponentRow::new("Health", vec![FieldRow::new("hp", "80")]),
                ],
            ),
            EntityRow::new(2, "Crate", vec![ComponentRow::new("Transform", vec![])]),
        ],
    };
    let mut selected = Some(1);
    let mut god_mode = false;
    let mut speed = 4.5f32;

    ui.input.set_mouse(Vec2::new(-10.0, -10.0), false, false, false);
    ui.begin_frame();
    overlay.draw(
        &mut ui,
        &PerfStats { memory_mb: 252.0, draw_calls: 128, triangles: 84_000, entity_count: 2 },
    );
    if ui.begin_window("Inspector", Vec2::new(380.0, 16.0), Vec2::new(380.0, 360.0)) {
        draw_ecs_inspector(&mut ui, &ecs, "", &mut selected);
        ui.separator();
        ui.checkbox("God mode", &mut god_mode);
        ui.slider_f32("Move speed", &mut speed, 0.0, 10.0);
        if ui.button("Respawn") {
            println!("(respawn clicked)");
        }
    }
    ui.end_window();

    // Gizmo for the selected entity, projected into the same draw list.
    let viewport = Rect::from_pos_size(Vec2::ZERO, ui.input.display_size);
    let view = Mat4::look_at(Vec3::new(3.0, 3.0, 5.0), Vec3::ZERO, Vec3::Y);
    let proj = Mat4::perspective(1.0, 1280.0 / 720.0, 0.1, 100.0);
    draw_gizmo(
        ui.draw_list_mut(),
        &Transform::default(),
        GizmoMode::Translate,
        GizmoSpace::World,
        1.5,
        proj.mul_mat(view),
        viewport,
        Some(Axis::X),
    );

    let draw_list = ui.end_frame();
    println!("draw commands: {}", draw_list.len());
    for kind in ["filled_rect", "rect_outline", "line", "polyline", "triangle", "text"] {
        println!("  {kind}: {}", draw_list.count_kind(kind));
    }
    println!("first texts: {:?}", &draw_list.texts()[..5.min(draw_list.texts().len())]);
    println!("selected entity: {selected:?}, god_mode={god_mode}, speed={speed}");
}
