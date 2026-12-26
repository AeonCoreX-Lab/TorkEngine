//! Tests for the four impulse style backends (Bullet /
//! ReactPhysics3D / Newton / PhysX-style), each behind its own
//! feature. The same contract runs per backend: gravity fall,
//! bounce, ground rest + sleep, box stack (pair collision),
//! friction, impulse wake, and `create_world` selection.

#[allow(unused_macros)]
macro_rules! backend_tests {
    ($module:ident, $world:ident, $backend:expr) => {
        mod $module {
            use tork_physics::{
                create_world, Backend, BodyDesc, PhysicsWorld, Shape, Vec3,
            };
            #[allow(unused_imports)]
            use tork_physics::$world;

            fn ground(w: &mut $world) {
                let mut desc = BodyDesc::fixed(
                    Shape::Box { half_extents: Vec3(50.0, 0.5, 50.0) },
                    Vec3(0.0, -0.5, 0.0),
                );
                desc.friction = 0.8;
                w.add_body(desc);
            }

            #[test]
            fn gravity_fall_and_acceleration() {
                let mut w = <$world>::earth();
                let ball = w.add_body(BodyDesc::dynamic(
                    Shape::Ball { radius: 0.5 },
                    Vec3(0.0, 10.0, 0.0),
                ));
                for _ in 0..30 {
                    w.step(1.0 / 60.0);
                }
                let pos = w.position(ball).unwrap();
                let vel = w.velocity(ball).unwrap();
                assert!((pos.1 - 8.77).abs() < 0.2, "y={}", pos.1);
                assert!((vel.1 + 4.9).abs() < 0.35, "vy={}", vel.1);
                assert_eq!(w.backend(), $backend);
            }

            #[test]
            fn ball_bounces_with_restitution() {
                let mut w = <$world>::earth();
                ground(&mut w);
                let mut desc = BodyDesc::dynamic(
                    Shape::Ball { radius: 0.5 },
                    Vec3(0.0, 3.0, 0.0),
                );
                desc.restitution = 0.8;
                let ball = w.add_body(desc);
                let mut max_rebound_vy = 0.0f32;
                let mut bounced_up_to = 0.0f32;
                let mut hit_ground = false;
                for _ in 0..720 {
                    w.step(1.0 / 60.0);
                    let pos = w.position(ball).unwrap();
                    let vel = w.velocity(ball).unwrap();
                    assert!(pos.1 > 0.4, "sank through ground: y={}", pos.1);
                    if pos.1 < 0.6 {
                        hit_ground = true;
                    }
                    if hit_ground {
                        max_rebound_vy = max_rebound_vy.max(vel.1);
                        bounced_up_to = bounced_up_to.max(pos.1);
                    }
                }
                assert!(hit_ground);
                // Impact speed ~7 m/s, e=0.8: rebound must be
                // clearly upward and regain real height.
                assert!(max_rebound_vy > 2.5, "rebound vy={max_rebound_vy}");
                assert!(bounced_up_to > 1.2, "bounce height {bounced_up_to}");
                // And eventually settle.
                let pos = w.position(ball).unwrap();
                assert!((pos.1 - 0.5).abs() < 0.05, "settled y={}", pos.1);
            }

            #[test]
            fn ball_rests_on_ground_and_sleeps() {
                let mut w = <$world>::earth();
                ground(&mut w);
                let ball = w.add_body(BodyDesc::dynamic(
                    Shape::Ball { radius: 0.5 },
                    Vec3(0.0, 2.0, 0.0),
                ));
                for _ in 0..360 {
                    w.step(1.0 / 60.0);
                }
                let pos = w.position(ball).unwrap();
                assert!((pos.1 - 0.5).abs() < 0.03, "y={}", pos.1);
                assert!(w.velocity(ball).unwrap().1.abs() < 0.05);
                assert!(w.is_sleeping(ball), "resting ball should sleep");
                // Impulse wakes it.
                assert!(w.apply_impulse(ball, Vec3(0.0, 3.0, 0.0)));
                assert!(!w.is_sleeping(ball));
                w.step(1.0 / 60.0);
                assert!(w.velocity(ball).unwrap().1 > 0.5);
            }

            #[test]
            fn boxes_stack_via_pair_collision() {
                let mut w = <$world>::earth();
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
                        (pos.1 - expected).abs() < 0.06,
                        "box {i} y={} expected ~{expected}",
                        pos.1
                    );
                    assert!(pos.0.abs() < 0.05 && pos.2.abs() < 0.05);
                }
            }

            #[test]
            fn friction_slows_sliding_box() {
                let mut w = <$world>::earth();
                ground(&mut w);
                let mut desc = BodyDesc::dynamic(
                    Shape::Box { half_extents: Vec3(0.5, 0.5, 0.5) },
                    Vec3(0.0, 0.51, 0.0),
                );
                desc.friction = 0.8;
                let block = w.add_body(desc);
                // Shove sideways: mass = density * volume = 1, so
                // impulse 3 -> vx ~3 m/s.
                assert!(w.apply_impulse(block, Vec3(3.0, 0.0, 0.0)));
                w.step(1.0 / 60.0);
                let start_vx = w.velocity(block).unwrap().0;
                assert!(start_vx > 2.0, "vx after shove {start_vx}");
                for _ in 0..180 {
                    w.step(1.0 / 60.0);
                }
                let vel = w.velocity(block).unwrap();
                let pos = w.position(block).unwrap();
                assert!(vel.0.abs() < 0.2, "friction left vx={}", vel.0);
                assert!(pos.0 > 0.3, "block should have slid: x={}", pos.0);
                assert!((pos.1 - 0.5).abs() < 0.05, "y={}", pos.1);
            }

            #[test]
            fn pair_collision_transfers_momentum() {
                // Two balls head-on in zero gravity: equal masses
                // with restitution swap velocities.
                let mut w = <$world>::new(Vec3(0.0, 0.0, 0.0));
                let mut desc_a = BodyDesc::dynamic(
                    Shape::Ball { radius: 0.5 },
                    Vec3(-2.0, 0.0, 0.0),
                );
                desc_a.restitution = 0.9;
                desc_a.friction = 0.0;
                let a = w.add_body(desc_a);
                let mut desc_b = BodyDesc::dynamic(
                    Shape::Ball { radius: 0.5 },
                    Vec3(2.0, 0.0, 0.0),
                );
                desc_b.restitution = 0.9;
                desc_b.friction = 0.0;
                let b = w.add_body(desc_b);
                // Mass = 4/3 pi r^3 ~0.524; impulse for vx=2.
                let mass = 4.0 / 3.0 * std::f32::consts::PI * 0.125;
                w.apply_impulse(a, Vec3(2.0 * mass, 0.0, 0.0));
                w.apply_impulse(b, Vec3(-2.0 * mass, 0.0, 0.0));
                for _ in 0..180 {
                    w.step(1.0 / 60.0);
                }
                let va = w.velocity(a).unwrap();
                let vb = w.velocity(b).unwrap();
                assert!(va.0 < -1.2, "a should rebound: vx={}", va.0);
                assert!(vb.0 > 1.2, "b should rebound: vx={}", vb.0);
                assert!(w.position(a).unwrap().0 < w.position(b).unwrap().0);
            }

            #[test]
            fn create_world_selects_this_backend() {
                let mut world =
                    create_world($backend, Vec3(0.0, -9.81, 0.0))
                        .expect("feature on: backend must be available");
                assert_eq!(world.backend(), $backend);
                assert!($backend.is_available());
                assert!(Backend::available().any(|b| b == $backend));
                world.add_body(BodyDesc::fixed(
                    Shape::Box { half_extents: Vec3(50.0, 0.5, 50.0) },
                    Vec3(0.0, -0.5, 0.0),
                ));
                let ball = world.add_body(BodyDesc::dynamic(
                    Shape::Ball { radius: 0.5 },
                    Vec3(0.0, 3.0, 0.0),
                ));
                for _ in 0..240 {
                    world.step(1.0 / 60.0);
                }
                assert!((world.position(ball).unwrap().1 - 0.5).abs() < 0.05);
                let hit = world.raycast_down(Vec3(0.0, 10.0, 0.0), 20.0);
                assert!(hit.is_some() && hit.unwrap() < 10.0);
                assert!(world.remove_body(ball));
                assert_eq!(world.body_count(), 1);
            }
        }
    };
}

#[cfg(feature = "bullet")]
backend_tests!(bullet, BulletStyleWorld, Backend::Bullet);
#[cfg(feature = "reactphysics3d")]
backend_tests!(
    reactphysics3d,
    ReactPhysics3DStyleWorld,
    Backend::ReactPhysics3D
);
#[cfg(feature = "newton")]
backend_tests!(newton, NewtonStyleWorld, Backend::Newton);
#[cfg(feature = "physx")]
backend_tests!(physx, PhysXStyleWorld, Backend::PhysX);
