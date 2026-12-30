//! Contract tests for the real upstream backends, each behind
//! its own `*-upstream` feature. With no upstream feature on
//! this file is empty. Tolerances are loose: these verify the
//! bridge wiring (gravity, collision, impulse, removal,
//! raycast), not each engine's solver quality.

#[allow(unused_macros)]
macro_rules! upstream_tests {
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
            fn gravity_fall() {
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
                assert!((pos.1 - 8.77).abs() < 0.35, "y={}", pos.1);
                assert!((vel.1 + 4.9).abs() < 0.6, "vy={}", vel.1);
                assert_eq!(w.backend(), $backend);
            }

            #[test]
            fn ball_rests_on_ground() {
                let mut w = <$world>::earth();
                ground(&mut w);
                let ball = w.add_body(BodyDesc::dynamic(
                    Shape::Ball { radius: 0.5 },
                    Vec3(0.0, 3.0, 0.0),
                ));
                for _ in 0..360 {
                    w.step(1.0 / 60.0);
                }
                let pos = w.position(ball).unwrap();
                assert!((pos.1 - 0.5).abs() < 0.1, "y={}", pos.1);
                assert_eq!(w.body_count(), 2);
            }

            #[test]
            fn capsule_and_box_rest() {
                let mut w = <$world>::earth();
                ground(&mut w);
                let capsule = w.add_body(BodyDesc::dynamic(
                    Shape::Capsule { half_height: 0.5, radius: 0.3 },
                    Vec3(-2.0, 3.0, 0.0),
                ));
                let bx = w.add_body(BodyDesc::dynamic(
                    Shape::Box { half_extents: Vec3(0.5, 0.5, 0.5) },
                    Vec3(2.0, 3.0, 0.0),
                ));
                for _ in 0..360 {
                    w.step(1.0 / 60.0);
                }
                let cp = w.position(capsule).unwrap();
                let bp = w.position(bx).unwrap();
                // Capsule may tip over; centre stays above ground
                // and below its upright rest height + slack.
                assert!(cp.1 > 0.2 && cp.1 < 1.0, "capsule y={}", cp.1);
                assert!((bp.1 - 0.5).abs() < 0.1, "box y={}", bp.1);
            }

            #[test]
            fn impulse_remove_raycast() {
                let mut w = <$world>::earth();
                ground(&mut w);
                let ball = w.add_body(BodyDesc::dynamic(
                    Shape::Ball { radius: 0.5 },
                    Vec3(0.0, 0.5, 0.0),
                ));
                for _ in 0..120 {
                    w.step(1.0 / 60.0);
                }
                assert!(w.apply_impulse(ball, Vec3(0.0, 5.0, 0.0)));
                for _ in 0..10 {
                    w.step(1.0 / 60.0);
                }
                assert!(
                    w.position(ball).unwrap().1 > 0.7,
                    "impulse did not lift ball"
                );
                let hit = w
                    .raycast_down(Vec3(5.0, 10.0, 0.0), 20.0)
                    .expect("ray should hit ground");
                assert!((hit - 10.0).abs() < 0.2, "hit={hit}");
                assert!(w.remove_body(ball));
                assert!(!w.remove_body(ball));
                assert!(w.position(ball).is_none());
                assert_eq!(w.body_count(), 1);
            }

            #[test]
            fn create_world_selects_upstream() {
                let mut w =
                    create_world($backend, Vec3(0.0, -9.81, 0.0)).unwrap();
                assert_eq!(w.backend(), $backend);
                let ball = w.add_body(BodyDesc::dynamic(
                    Shape::Ball { radius: 0.5 },
                    Vec3(0.0, 5.0, 0.0),
                ));
                for _ in 0..30 {
                    w.step(1.0 / 60.0);
                }
                assert!(w.position(ball).unwrap().1 < 5.0);
                let _ = Backend::default();
            }
        }
    };
}

#[cfg(feature = "bullet-upstream")]
upstream_tests!(bullet_upstream, BulletUpstreamWorld, Backend::Bullet);
#[cfg(feature = "reactphysics3d-upstream")]
upstream_tests!(
    reactphysics3d_upstream,
    ReactPhysics3DUpstreamWorld,
    Backend::ReactPhysics3D
);
#[cfg(feature = "newton-upstream")]
upstream_tests!(newton_upstream, NewtonUpstreamWorld, Backend::Newton);
#[cfg(feature = "physx-upstream")]
upstream_tests!(physx_upstream, PhysXUpstreamWorld, Backend::PhysX);
#[cfg(feature = "avian-upstream")]
upstream_tests!(avian_upstream, AvianUpstreamWorld, Backend::Avian);
#[cfg(feature = "mujoco-upstream")]
upstream_tests!(mujoco_upstream, MuJoCoUpstreamWorld, Backend::MuJoCo);
