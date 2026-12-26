//! End-to-end frame tests: drive the UI with synthetic mouse input the
//! way a host would, across multiple frames, and check widget results
//! plus the generated draw list.

use tork_debugui::*;

fn frame(ui: &mut Ui, mouse: Vec2, left_down: bool) {
    ui.input.set_mouse(mouse, left_down, false, false);
    ui.begin_frame();
}

/// One full click (press frame + release frame) at `pos`, running
/// `build` in both frames. Returns whatever the release frame produced.
fn click<R>(ui: &mut Ui, pos: Vec2, mut build: impl FnMut(&mut Ui) -> R) -> R {
    frame(ui, pos, true);
    let _ = build(ui);
    ui.end_frame();
    frame(ui, pos, false);
    let result = build(ui);
    ui.end_frame();
    result
}

#[test]
fn button_clicks_only_on_release_inside() {
    let mut ui = Ui::new();
    let build = |ui: &mut Ui| {
        let mut clicked = false;
        if ui.begin_window("Debug", Vec2::new(0.0, 0.0), Vec2::new(300.0, 200.0)) {
            clicked = ui.button("Respawn");
        }
        ui.end_window();
        clicked
    };
    // First frame to learn where the button landed.
    frame(&mut ui, Vec2::new(-10.0, -10.0), false);
    assert!(!build(&mut ui));
    let btn = ui.last_item_rect();
    ui.end_frame();

    // Press inside, release inside -> click.
    assert!(click(&mut ui, btn.center(), build));
    // Press inside, release far outside -> no click.
    frame(&mut ui, btn.center(), true);
    assert!(!build(&mut ui));
    ui.end_frame();
    frame(&mut ui, Vec2::new(500.0, 500.0), false);
    assert!(!build(&mut ui));
    ui.end_frame();
}

#[test]
fn checkbox_and_slider_and_tree() {
    let mut ui = Ui::new();
    let mut god = false;
    let mut speed = 5.0f32;
    // Layout discovery frame.
    let mut checkbox_rect = Rect::new(Vec2::ZERO, Vec2::ZERO);
    let mut slider_rect = Rect::new(Vec2::ZERO, Vec2::ZERO);
    let mut tree_rect = Rect::new(Vec2::ZERO, Vec2::ZERO);
    frame(&mut ui, Vec2::new(-10.0, -10.0), false);
    if ui.begin_window("Debug", Vec2::new(0.0, 0.0), Vec2::new(400.0, 300.0)) {
        ui.checkbox("God mode", &mut god);
        checkbox_rect = ui.last_item_rect();
        ui.slider_f32("Speed", &mut speed, 0.0, 10.0);
        slider_rect = ui.last_item_rect();
        ui.tree_node("Advanced");
        tree_rect = ui.last_item_rect();
    }
    ui.end_window();
    ui.end_frame();
    assert!(!god);

    // Click checkbox -> toggles on.
    let mut build_checkbox = |ui: &mut Ui| {
        if ui.begin_window("Debug", Vec2::new(0.0, 0.0), Vec2::new(400.0, 300.0)) {
            ui.checkbox("God mode", &mut god);
        }
        ui.end_window();
    };
    click(&mut ui, checkbox_rect.center(), &mut build_checkbox);
    assert!(god);

    // Drag slider to 75% of the track -> value ~7.5.
    let track_x = slider_rect.min.x + ui.style.slider_width * 0.75;
    let pos = Vec2::new(track_x, slider_rect.center().y);
    frame(&mut ui, pos, true);
    if ui.begin_window("Debug", Vec2::new(0.0, 0.0), Vec2::new(400.0, 300.0)) {
        ui.checkbox("God mode", &mut god);
        assert!(ui.slider_f32("Speed", &mut speed, 0.0, 10.0));
    }
    ui.end_window();
    ui.end_frame();
    assert!((speed - 7.5).abs() < 0.01, "speed={speed}");
    frame(&mut ui, pos, false);
    if ui.begin_window("Debug", Vec2::new(0.0, 0.0), Vec2::new(400.0, 300.0)) {
        ui.checkbox("God mode", &mut god);
        ui.slider_f32("Speed", &mut speed, 0.0, 10.0);
    }
    ui.end_window();
    ui.end_frame();

    // Tree starts closed, click opens it and children draw.
    let mut build_tree = |ui: &mut Ui| {
        let mut open = false;
        if ui.begin_window("Debug", Vec2::new(0.0, 0.0), Vec2::new(400.0, 300.0)) {
            ui.checkbox("God mode", &mut god);
            ui.slider_f32("Speed", &mut speed, 0.0, 10.0);
            open = ui.tree_node("Advanced");
            if open {
                ui.text("secret option");
                ui.tree_pop();
            }
        }
        ui.end_window();
        open
    };
    frame(&mut ui, Vec2::new(-10.0, -10.0), false);
    assert!(!build_tree(&mut ui));
    assert!(!ui.draw_list().texts().contains(&"secret option"));
    ui.end_frame();
    assert!(click(&mut ui, tree_rect.center(), &mut build_tree));
    frame(&mut ui, Vec2::new(-10.0, -10.0), false);
    assert!(build_tree(&mut ui), "tree state persists across frames");
    assert!(ui.draw_list().texts().contains(&"secret option"));
    ui.end_frame();
}

#[test]
fn window_drag_resize_collapse() {
    let mut ui = Ui::new();
    let build = |ui: &mut Ui| {
        let visible = ui.begin_window("Win", Vec2::new(100.0, 100.0), Vec2::new(300.0, 200.0));
        if visible {
            ui.text("body text");
        }
        ui.end_window();
        visible
    };
    frame(&mut ui, Vec2::new(-10.0, -10.0), false);
    assert!(build(&mut ui));
    ui.end_frame();

    // Drag by the title bar: press at (200,110), move to (260,150).
    frame(&mut ui, Vec2::new(200.0, 110.0), true);
    build(&mut ui);
    ui.end_frame();
    frame(&mut ui, Vec2::new(260.0, 150.0), true);
    build(&mut ui);
    ui.end_frame();
    frame(&mut ui, Vec2::new(260.0, 150.0), false);
    build(&mut ui);
    // Window moved by (+60,+40): title text now at x=100+60+24.
    let title_pos = ui
        .draw_list()
        .cmds()
        .iter()
        .find_map(|c| match &c.primitive {
            Primitive::Text { pos, text, .. } if text == "Win" => Some(*pos),
            _ => None,
        })
        .unwrap();
    assert!((title_pos.x - 184.0).abs() < 0.01, "title x={}", title_pos.x);
    ui.end_frame();

    // Collapse via the arrow box at new pos (160,140)+~ (11,11).
    assert!(!click(&mut ui, Vec2::new(171.0, 151.0), build));
    frame(&mut ui, Vec2::new(-10.0, -10.0), false);
    assert!(!build(&mut ui), "collapsed persists");
    assert!(!ui.draw_list().texts().contains(&"body text"));
    assert!(ui.is_window_collapsed("Win"));
    ui.end_frame();
    // Expand again.
    assert!(click(&mut ui, Vec2::new(171.0, 151.0), build));
}

#[test]
fn full_overlay_frame_draw_list() {
    let mut ui = Ui::new();
    let mut overlay = PerfOverlay::new(120);
    for i in 0..60 {
        overlay.push_frame(1.0 / 60.0, 200.0 + i as f32);
    }
    let ecs = EcsSnapshot {
        entities: vec![EntityRow::new(
            1,
            "Player",
            vec![ComponentRow::new("Health", vec![FieldRow::new("hp", "80")])],
        )],
    };
    let physics = PhysicsSnapshot {
        colliders: vec![ColliderRow {
            id: 1,
            entity: Some(1),
            name: "player".into(),
            kind: ColliderKind::Capsule { radius: 0.4, half_height: 0.9 },
            center: [0.0, 1.0, 0.0],
            is_sensor: false,
            is_static: false,
            layer: 2,
            mask: 1,
        }],
        gravity: [0.0, -9.81, 0.0],
        step_ms: 0.3,
        contact_count: 2,
    };
    let mut selected = None;
    let mut filter = ColliderFilter::default();
    frame(&mut ui, Vec2::new(-10.0, -10.0), false);
    overlay.draw(
        &mut ui,
        &PerfStats { memory_mb: 260.0, draw_calls: 10, triangles: 5000, entity_count: 1 },
    );
    if ui.begin_window("ECS", Vec2::new(380.0, 16.0), Vec2::new(360.0, 300.0)) {
        draw_ecs_inspector(&mut ui, &ecs, "", &mut selected);
    }
    ui.end_window();
    if ui.begin_window("Physics", Vec2::new(380.0, 340.0), Vec2::new(420.0, 260.0)) {
        assert_eq!(draw_physics_colliders(&mut ui, &physics, &mut filter), 1);
    }
    ui.end_window();
    // Gizmo drawn into the same draw list.
    let vp = Rect::from_pos_size(Vec2::ZERO, ui.input.display_size);
    let view = Mat4::look_at(Vec3::new(3.0, 3.0, 5.0), Vec3::ZERO, Vec3::Y);
    let proj = Mat4::perspective(1.0, 1280.0 / 720.0, 0.1, 100.0);
    draw_gizmo(
        ui.draw_list_mut(),
        &Transform::default(),
        GizmoMode::Translate,
        GizmoSpace::World,
        1.5,
        proj.mul_mat(view),
        vp,
        None,
    );
    let dl = ui.end_frame();
    assert!(dl.len() > 40, "rich frame, got {} cmds", dl.len());
    assert!(dl.count_kind("text") > 10);
    assert!(dl.count_kind("polyline") >= 3, "graphs");
    assert!(dl.count_kind("line") >= 3, "gizmo axes");
    // Every command carries a non-empty clip.
    assert!(dl.cmds().iter().all(|c| c.clip.width() > 0.0 && c.clip.height() > 0.0));
}

#[test]
fn ecs_selection_click() {
    let mut ui = Ui::new();
    let ecs = EcsSnapshot {
        entities: vec![
            EntityRow::new(1, "Player", vec![]),
            EntityRow::new(2, "Crate", vec![]),
        ],
    };
    let mut selected: Option<u64> = None;
    // Discovery frame: find the second row by scanning selectable rects
    // indirectly — rows are one row_height apart after the header.
    frame(&mut ui, Vec2::new(-10.0, -10.0), false);
    if ui.begin_window("ECS", Vec2::new(0.0, 0.0), Vec2::new(400.0, 300.0)) {
        draw_ecs_inspector(&mut ui, &ecs, "", &mut selected);
    }
    ui.end_window();
    let last_row = ui.last_item_rect(); // second entity row
    ui.end_frame();
    let mut build = |ui: &mut Ui| {
        let mut changed = false;
        if ui.begin_window("ECS", Vec2::new(0.0, 0.0), Vec2::new(400.0, 300.0)) {
            changed = draw_ecs_inspector(ui, &ecs, "", &mut selected);
        }
        ui.end_window();
        changed
    };
    assert!(click(&mut ui, last_row.center(), &mut build));
    assert_eq!(selected, Some(2));
}
