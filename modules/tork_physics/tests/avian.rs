//! Avian-style XPBD backend tests (feature `avian`).
//! Gravity fall, ground collision/rest, stacking, plus the
//! shared PhysicsWorld contract (impulse/remove/raycast).

use tork_physics::{
    create_world, AvianStyleWorld, Backend, BodyDesc, PhysicsWorld, Shape,
    Vec3,
};

fn ground(w: &mut AvianStyleWorld) {
    w.add_body(BodyDesc::fixed(
        Shape::Box { half_extents: Vec3(50.0, 0.5, 50.0) },
        Vec3(0.0, -0.5, 0.0),
    ));
}

#[test]
fn gravity_makes_body_fall_and_accelerate() {
    let mut w = AvianStyleWorld::earth();
    let ball = w.add_body(BodyDesc::dynamic(
        Shape::Ball { radius: 0.5 },
        Vec3(0.0, 10.0, 0.0),
    ));
    // No ground: free fall for 0.5 s.
    for _ in 0..30 {
        w.step(1.0 / 60.0);
    }
    let pos = w.position(ball).unwrap();
    let vel = w.velocity(ball).unwrap();
    // y = 10 - 0.5*9.81*0.25 ~= 8.77, vy ~= -4.9.
    assert!((pos.1 - 8.77).abs() < 0.15, "y={}", pos.1);
    assert!((vel.1 + 4.9).abs() < 0.3, "vy={}", vel.1);
    assert_eq!(w.backend(), Backend::Avian);
}

#[test]
fn ball_collides_with_ground_and_rests() {
    let mut w = AvianStyleWorld::earth();
    ground(&mut w);
    let ball = w.add_body(BodyDesc::dynamic(
        Shape::Ball { radius: 0.5 },
        Vec3(0.0, 5.0, 0.0),
    ));
    for _ in 0..240 {
        w.step(1.0 / 60.0);
    }
    let pos = w.position(ball).unwrap();
    // Radius 0.5 resting on ground top y=0, not sunk, not bouncing.
    assert!((pos.1 - 0.5).abs() < 0.03, "y={}", pos.1);
    let vel = w.velocity(ball).unwrap();
    assert!(vel.1.abs() < 0.05, "vy={}", vel.1);
}

#[test]
fn capsule_rests_upright_on_ground() {
    let mut w = AvianStyleWorld::earth();
    ground(&mut w);
    let cap = w.add_body(BodyDesc::dynamic(
        Shape::Capsule { half_height: 0.5, radius: 0.3 },
        Vec3(0.0, 3.0, 0.0),
    ));
    for _ in 0..240 {
        w.step(1.0 / 60.0);
    }
    let pos = w.position(cap).unwrap();
    assert!((pos.1 - 0.8).abs() < 0.03, "y={}", pos.1);
}

#[test]
fn boxes_stack_and_rest() {
    let mut w = AvianStyleWorld::earth();
    ground(&mut w);
    let mut boxes = Vec::new();
    for i in 0..3 {
        boxes.push(w.add_body(BodyDesc::dynamic(
            Shape::Box { half_extents: Vec3(0.5, 0.5, 0.5) },
            Vec3(0.0, 0.51 + i as f32 * 1.02, 0.0),
        )));
    }
    for _ in 0..360 {
        w.step(1.0 / 60.0);
    }
    for (i, id) in boxes.iter().enumerate() {
        let pos = w.position(*id).unwrap();
        let expected = 0.5 + i as f32;
        assert!(
            (pos.1 - expected).abs() < 0.05,
            "box {i} y={} expected ~{expected}",
            pos.1
        );
        assert!(pos.0.abs() < 0.05 && pos.2.abs() < 0.05, "drift {pos:?}");
        let vel = w.velocity(*id).unwrap();
        assert!(vel.1.abs() < 0.05, "box {i} vy={}", vel.1);
    }
}

#[test]
fn impulse_remove_raycast_and_create_world() {
    // Runtime selection reaches the Avian-style backend.
    let mut boxed = create_world(Backend::Avian, Vec3(0.0, -9.81, 0.0))
        .expect("avian feature on: backend must be available");
    assert_eq!(boxed.backend(), Backend::Avian);
    assert!(Backend::Avian.is_available());
    boxed.add_body(BodyDesc::fixed(
        Shape::Box { half_extents: Vec3(50.0, 0.5, 50.0) },
        Vec3(0.0, -0.5, 0.0),
    ));
    let ball = boxed.add_body(BodyDesc::dynamic(
        Shape::Ball { radius: 0.5 },
        Vec3(0.0, 5.0, 0.0),
    ));
    for _ in 0..240 {
        boxed.step(1.0 / 60.0);
    }
    assert!(boxed.apply_impulse(ball, Vec3(0.0, 5.0, 0.0)));
    boxed.step(1.0 / 60.0);
    assert!(boxed.velocity(ball).unwrap().1 > 0.5);
    let hit = boxed.raycast_down(Vec3(0.0, 10.0, 0.0), 20.0);
    assert!(hit.is_some() && hit.unwrap() < 10.0);
    assert!(boxed.remove_body(ball));
    assert_eq!(boxed.body_count(), 1);
    assert!(boxed.position(ball).is_none());
    assert!(!boxed.remove_body(ball));
}
