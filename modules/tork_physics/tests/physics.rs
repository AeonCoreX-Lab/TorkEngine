use tork_physics::{Backend, BodyDesc, GameType, PhysicsWorld, RapierWorld, Shape, Vec3};

fn world_with_ground() -> (RapierWorld, tork_physics::BodyId) {
    let mut w = RapierWorld::earth();
    w.add_body(BodyDesc::fixed(
        Shape::Box { half_extents: Vec3(50.0, 0.5, 50.0) },
        Vec3(0.0, -0.5, 0.0),
    ));
    let ball = w.add_body(BodyDesc::dynamic(
        Shape::Ball { radius: 0.5 },
        Vec3(0.0, 5.0, 0.0),
    ));
    (w, ball)
}

#[test]
fn ball_falls_and_rests_on_ground() {
    let (mut w, ball) = world_with_ground();
    for _ in 0..240 {
        w.step(1.0 / 60.0);
    }
    let pos = w.position(ball).unwrap();
    // Ball radius 0.5 resting on ground top y=0.
    assert!((pos.1 - 0.5).abs() < 0.05, "y={}", pos.1);
    let vel = w.velocity(ball).unwrap();
    assert!(vel.1.abs() < 0.1, "vy={}", vel.1);
}

#[test]
fn impulse_and_remove_and_raycast() {
    let (mut w, ball) = world_with_ground();
    for _ in 0..240 { w.step(1.0 / 60.0); }
    assert!(w.apply_impulse(ball, Vec3(0.0, 5.0, 0.0)));
    w.step(1.0 / 60.0);
    assert!(w.velocity(ball).unwrap().1 > 0.5);
    // Ray down from above the ball hits something within 10m.
    let hit = w.raycast_down(Vec3(0.0, 10.0, 0.0), 20.0);
    assert!(hit.is_some() && hit.unwrap() < 10.0);
    assert!(w.remove_body(ball));
    assert_eq!(w.body_count(), 1);
    assert!(w.position(ball).is_none());
}

#[test]
fn backend_selection_by_game_type() {
    assert_eq!(Backend::default(), Backend::Jolt);
    assert_eq!(Backend::recommended(GameType::SimulationHeavy), Backend::Rapier);
    assert_eq!(Backend::recommended(GameType::EcsDriven), Backend::Avian);
    assert_eq!(Backend::recommended(GameType::Vehicle), Backend::Jolt);
    assert_eq!(Backend::recommended(GameType::SoftBody), Backend::Bullet);
    assert_eq!(Backend::Rapier.licence(), "Apache-2.0");
    assert_eq!(Backend::Jolt.licence(), "MIT");
    assert!(Backend::Bullet.licence().starts_with("zlib"));
}
