//! tork_compnet — competitive FPS server layer for TorkEngine.
//!
//! The server-side pieces a Valorant-style tactical shooter needs,
//! as clean-room TorkEngine implementations of the well-known ideas:
//!
//! - [`clock`]: 128-tick fixed simulation clock with sub-tick
//!   (microsecond) input timestamps and stamp validation.
//! - [`lagcomp`]: lag-compensation rewind hit validation — per-player
//!   hitbox history ring buffers, interpolation back to the shot
//!   moment, nearest-hit ray test, explicit rewind cap.
//! - [`visibility`]: server-side anti-wallhack culling — PVS grid
//!   plus line-of-sight filter, so hidden players' state is never
//!   sent to a client in the first place.
//! - [`spray`]: deterministic (seeded) spray pattern and the
//!   counter-strafe movement-accuracy model.
//! - [`geom`]: the small vector/ray/hitbox geometry the above share.
//!
//! Zero external dependencies (std only), MIT (AeonCoreX). Time is
//! caller-driven everywhere; nothing reads the wall clock.
//!
//! Honest limits: this crate decides and validates; it does not move
//! bytes (see `tork_net`), simulate physics, synchronise client
//! clocks, or render. Hitscan only — projectile travel and material
//! penetration are game systems above this layer.
//!
//! ```rust
//! use tork_compnet::clock::SimTime;
//! use tork_compnet::geom::{Hitbox, Ray, Shape, Vec3};
//! use tork_compnet::lagcomp::{LagComp, ShotVerdict};
//!
//! let mut server = LagComp::default(); // 200 ms rewind cap
//! let head = vec![Hitbox::new(
//!     0,
//!     Shape::Sphere { center: Vec3::new(0.0, 1.7, 10.0), radius: 0.15 },
//!     4.0,
//! )];
//! server.record(2, SimTime::from_micros(0), head);
//! let ray = Ray::new(Vec3::new(0.0, 1.7, 0.0), Vec3::new(0.0, 0.0, 1.0));
//! // Fired at t=0, arrived 80 ms later: rewound and validated.
//! let verdict = server.validate_shot(
//!     1, &ray, SimTime::from_micros(0), SimTime::from_micros(80_000), 100.0,
//! );
//! assert!(matches!(verdict, ShotVerdict::Hit { target: 2, .. }));
//! ```

pub mod clock;
pub mod geom;
pub mod lagcomp;
pub mod spray;
pub mod visibility;

pub use clock::{validate_stamp, SimTime, StampVerdict, TickClock, TICK_RATE_HZ};
pub use geom::{Hitbox, Ray, Shape, Vec3};
pub use lagcomp::{LagComp, RejectReason, ShotVerdict};
pub use spray::{AccuracyModel, RecoilOffset, SprayPattern, StrafeState, WeaponState};
pub use visibility::{cull_for_client, line_of_sight_clear, CullCandidate, PvsGrid, Wall};
