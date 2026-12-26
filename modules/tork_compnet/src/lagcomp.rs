//! Lag-compensation rewind hit validation.
//!
//! The server keeps a short ring-buffer history of every player's
//! hitboxes, stamped with sub-tick [`SimTime`]. When a shot arrives
//! stamped with the moment the shooter fired (on their screen), the
//! server *rewinds* every other player to that moment — interpolating
//! between the two bracketing snapshots — and ray-tests the shot
//! against the rewound hitboxes. The shooter is judged against what
//! they saw; everyone else's present is untouched.
//!
//! Fairness limits are explicit and enforced here:
//! - Rewind is capped (`max_rewind_us`, default 200 ms). A shot stamped
//!   older than that is rejected, not clamped-and-accepted, so a client
//!   cannot gain by artificially inflating its latency beyond the cap.
//! - Shots stamped in the future beyond a small tolerance are rejected.
//! - If no history covers the shot time, the shot is rejected rather
//!   than tested against the present (which would be a silent lie).
//!
//! Honest limit: this validates hitscan rays against hitbox volumes.
//! Projectile travel time, penetration through materials, and client
//! clock synchronisation are the game's responsibility; the shot stamp
//! must already be translated into server simulation time.

use std::collections::{HashMap, VecDeque};

use crate::clock::{validate_stamp, SimTime, StampVerdict, TICK_DURATION_US};
use crate::geom::{Hitbox, Ray};

/// One player's hitboxes at one moment.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerSnapshot {
    pub time: SimTime,
    pub hitboxes: Vec<Hitbox>,
}

/// Why a shot was not validated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RejectReason {
    /// Shot stamp is ahead of server time beyond tolerance.
    FromFuture,
    /// Shot stamp is older than the rewind cap.
    TooOld,
    /// No recorded history covers the shot time for any target
    /// (e.g. shot stamped before the first snapshot).
    NoHistory,
}

/// Outcome of validating one shot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShotVerdict {
    Hit {
        target: u64,
        hitbox_id: u32,
        damage_multiplier: f32,
        /// Distance along the ray to the rewound hitbox entry point.
        distance: f32,
        /// How far the world was rewound for this shot.
        rewound_us: u64,
    },
    Miss {
        rewound_us: u64,
    },
    Rejected(RejectReason),
}

/// Per-player hitbox history ring buffers plus shot validation.
#[derive(Clone, Debug)]
pub struct LagComp {
    max_rewind_us: u64,
    future_tolerance_us: u64,
    /// Snapshots kept per player. At 128 Hz, 64 snapshots ≈ 500 ms,
    /// comfortably above the default 200 ms rewind cap.
    capacity_per_player: usize,
    histories: HashMap<u64, VecDeque<PlayerSnapshot>>,
}

impl Default for LagComp {
    fn default() -> Self {
        Self::new(200_000)
    }
}

impl LagComp {
    pub fn new(max_rewind_us: u64) -> Self {
        LagComp {
            max_rewind_us,
            future_tolerance_us: TICK_DURATION_US,
            capacity_per_player: 64,
            histories: HashMap::new(),
        }
    }

    pub fn with_capacity_per_player(mut self, capacity: usize) -> Self {
        self.capacity_per_player = capacity.max(2);
        self
    }

    pub fn with_future_tolerance_us(mut self, tolerance_us: u64) -> Self {
        self.future_tolerance_us = tolerance_us;
        self
    }

    pub fn max_rewind_us(&self) -> u64 {
        self.max_rewind_us
    }

    /// Record a player's hitboxes at `time`. Call once per tick per
    /// player. Out-of-order or duplicate timestamps replace/ignore:
    /// a snapshot older than the newest recorded one is dropped
    /// (history must stay monotonic for interpolation), a snapshot at
    /// the same time replaces the previous one.
    pub fn record(&mut self, player: u64, time: SimTime, hitboxes: Vec<Hitbox>) {
        let history = self.histories.entry(player).or_default();
        if let Some(newest) = history.back() {
            if time < newest.time {
                return;
            }
            if time == newest.time {
                history.back_mut().unwrap().hitboxes = hitboxes;
                return;
            }
        }
        history.push_back(PlayerSnapshot { time, hitboxes });
        while history.len() > self.capacity_per_player {
            history.pop_front();
        }
        // Also prune anything far beyond the rewind window relative to
        // the newest snapshot, keeping one bracketing snapshot.
        let cutoff = time.saturating_sub_us(self.max_rewind_us);
        while history.len() > 2 && history[1].time < cutoff {
            history.pop_front();
        }
    }

    /// Remove a player entirely (disconnect / round reset).
    pub fn forget(&mut self, player: u64) {
        self.histories.remove(&player);
    }

    pub fn tracked_players(&self) -> usize {
        self.histories.len()
    }

    /// Hitboxes of `player` rewound to `time`, interpolated between the
    /// bracketing snapshots. `None` if the player is unknown or `time`
    /// predates the oldest snapshot. A `time` after the newest snapshot
    /// returns the newest snapshot (the shot is effectively "now").
    pub fn sample(&self, player: u64, time: SimTime) -> Option<Vec<Hitbox>> {
        let history = self.histories.get(&player)?;
        let oldest = history.front()?;
        if time < oldest.time {
            return None;
        }
        let newest = history.back()?;
        if time >= newest.time {
            return Some(newest.hitboxes.clone());
        }
        // Find bracketing pair (history is short; linear scan is fine
        // and branch-predictable).
        for pair in history.iter().zip(history.iter().skip(1)) {
            let (a, b) = pair;
            if time >= a.time && time <= b.time {
                let span = b.time.micros - a.time.micros;
                let t = if span == 0 {
                    0.0
                } else {
                    (time.micros - a.time.micros) as f32 / span as f32
                };
                return Some(interpolate_hitboxes(&a.hitboxes, &b.hitboxes, t));
            }
        }
        Some(newest.hitboxes.clone())
    }

    /// Validate a hitscan shot fired by `shooter` along `ray` at
    /// `shot_time` (server simulation time), arriving at `server_now`.
    ///
    /// Every other tracked player is rewound to `shot_time`; the
    /// nearest rewound hitbox entry along the ray wins. Wall occlusion
    /// is *not* tested here — the caller should first ray-test static
    /// geometry and pass its hit distance as `max_distance`, so a shot
    /// into a wall cannot hit a rewound player behind it.
    pub fn validate_shot(
        &self,
        shooter: u64,
        ray: &Ray,
        shot_time: SimTime,
        server_now: SimTime,
        max_distance: f32,
    ) -> ShotVerdict {
        let rewound_us = match validate_stamp(
            shot_time,
            server_now,
            self.future_tolerance_us,
            self.max_rewind_us,
        ) {
            StampVerdict::Ok { age_us } => age_us,
            StampVerdict::FromFuture { .. } => {
                return ShotVerdict::Rejected(RejectReason::FromFuture)
            }
            StampVerdict::TooOld { .. } => {
                return ShotVerdict::Rejected(RejectReason::TooOld)
            }
        };

        let mut best: Option<(u64, Hitbox, f32)> = None;
        let mut any_history = false;
        for (&player, _) in self.histories.iter() {
            if player == shooter {
                continue;
            }
            let Some(hitboxes) = self.sample(player, shot_time) else {
                continue;
            };
            any_history = true;
            for hitbox in hitboxes {
                if let Some(distance) = hitbox.shape.ray_hit(ray, max_distance) {
                    if best.as_ref().map_or(true, |(_, _, d)| distance < *d) {
                        best = Some((player, hitbox, distance));
                    }
                }
            }
        }

        match best {
            Some((target, hitbox, distance)) => ShotVerdict::Hit {
                target,
                hitbox_id: hitbox.id,
                damage_multiplier: hitbox.damage_multiplier,
                distance,
                rewound_us,
            },
            None if any_history => ShotVerdict::Miss { rewound_us },
            None => ShotVerdict::Rejected(RejectReason::NoHistory),
        }
    }
}

/// Interpolate hitboxes matched by id. Hitboxes present only in `a`
/// are kept as-is; the layout is expected to be stable per player.
fn interpolate_hitboxes(a: &[Hitbox], b: &[Hitbox], t: f32) -> Vec<Hitbox> {
    a.iter()
        .map(|ha| match b.iter().find(|hb| hb.id == ha.id) {
            Some(hb) => Hitbox {
                id: ha.id,
                shape: ha.shape.lerp(&hb.shape, t),
                damage_multiplier: ha.damage_multiplier,
            },
            None => *ha,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::{Shape, Vec3};

    fn player_at(x: f32) -> Vec<Hitbox> {
        vec![
            Hitbox::new(
                0,
                Shape::Sphere {
                    center: Vec3::new(x, 1.7, 10.0),
                    radius: 0.15,
                },
                4.0,
            ),
            Hitbox::new(
                1,
                Shape::Capsule {
                    a: Vec3::new(x, 0.9, 10.0),
                    b: Vec3::new(x, 1.5, 10.0),
                    radius: 0.25,
                },
                1.0,
            ),
        ]
    }

    fn ray_at(x: f32, y: f32) -> Ray {
        Ray::new(Vec3::new(x, y, 0.0), Vec3::new(0.0, 0.0, 1.0))
    }

    #[test]
    fn rewind_hits_where_target_was_not_where_it_is() {
        let mut lc = LagComp::default();
        // Target strafes from x=0 (t=0) to x=2 (t=100 ms).
        lc.record(2, SimTime::from_micros(0), player_at(0.0));
        lc.record(2, SimTime::from_micros(100_000), player_at(2.0));
        // Shooter fired at t=0 aiming at x=0; shot arrives at t=100 ms.
        let verdict = lc.validate_shot(
            1,
            &ray_at(0.0, 1.7),
            SimTime::from_micros(0),
            SimTime::from_micros(100_000),
            100.0,
        );
        match verdict {
            ShotVerdict::Hit {
                target,
                hitbox_id,
                damage_multiplier,
                rewound_us,
                ..
            } => {
                assert_eq!(target, 2);
                assert_eq!(hitbox_id, 0); // head
                assert_eq!(damage_multiplier, 4.0);
                assert_eq!(rewound_us, 100_000);
            }
            other => panic!("expected rewound headshot, got {other:?}"),
        }
        // The same aim at present time misses: target has moved away.
        let now_verdict = lc.validate_shot(
            1,
            &ray_at(0.0, 1.7),
            SimTime::from_micros(100_000),
            SimTime::from_micros(100_000),
            100.0,
        );
        assert_eq!(now_verdict, ShotVerdict::Miss { rewound_us: 0 });
    }

    #[test]
    fn interpolation_between_snapshots() {
        let mut lc = LagComp::default();
        lc.record(2, SimTime::from_micros(0), player_at(0.0));
        lc.record(2, SimTime::from_micros(100_000), player_at(2.0));
        let mid = lc.sample(2, SimTime::from_micros(50_000)).unwrap();
        assert_eq!(mid[0].shape.center(), Vec3::new(1.0, 1.7, 10.0));
        // Before history: none. After newest: newest.
        assert!(lc.sample(2, SimTime::from_micros(0)).is_some());
        let mut lc2 = LagComp::default();
        lc2.record(2, SimTime::from_micros(50_000), player_at(0.0));
        assert!(lc2.sample(2, SimTime::from_micros(0)).is_none());
        assert!(lc2.sample(2, SimTime::from_micros(999_000)).is_some());
        assert!(lc2.sample(99, SimTime::from_micros(50_000)).is_none());
    }

    #[test]
    fn rejects_future_too_old_and_no_history() {
        let mut lc = LagComp::new(200_000);
        lc.record(2, SimTime::from_micros(1_000_000), player_at(0.0));
        let now = SimTime::from_micros(1_000_000);
        assert_eq!(
            lc.validate_shot(1, &ray_at(0.0, 1.7), SimTime::from_micros(1_100_000), now, 100.0),
            ShotVerdict::Rejected(RejectReason::FromFuture)
        );
        assert_eq!(
            lc.validate_shot(1, &ray_at(0.0, 1.7), SimTime::from_micros(700_000), now, 100.0),
            ShotVerdict::Rejected(RejectReason::TooOld)
        );
        // Within rewind cap but before the first snapshot.
        assert_eq!(
            lc.validate_shot(1, &ray_at(0.0, 1.7), SimTime::from_micros(900_000), now, 100.0),
            ShotVerdict::Rejected(RejectReason::NoHistory)
        );
    }

    #[test]
    fn shooter_never_hits_self_and_nearest_target_wins() {
        let mut lc = LagComp::default();
        lc.record(1, SimTime::from_micros(0), player_at(0.0));
        // Near target at z=10 (player_at), far target also in line:
        // reuse player_at but the near one must win on distance.
        lc.record(2, SimTime::from_micros(0), player_at(0.0));
        let mut far = player_at(0.0);
        far[0].shape = Shape::Sphere {
            center: Vec3::new(0.0, 1.7, 20.0),
            radius: 0.15,
        };
        far[1].shape = Shape::Capsule {
            a: Vec3::new(0.0, 0.9, 20.0),
            b: Vec3::new(0.0, 1.5, 20.0),
            radius: 0.25,
        };
        lc.record(3, SimTime::from_micros(0), far);
        let verdict = lc.validate_shot(
            1,
            &ray_at(0.0, 1.7),
            SimTime::from_micros(0),
            SimTime::from_micros(0),
            100.0,
        );
        match verdict {
            ShotVerdict::Hit { target, distance, .. } => {
                assert_eq!(target, 2);
                assert!((distance - 9.85).abs() < 1e-4);
            }
            other => panic!("expected hit on nearest, got {other:?}"),
        }
        // Wall in front (max_distance from static ray test) blocks it.
        let blocked = lc.validate_shot(
            1,
            &ray_at(0.0, 1.7),
            SimTime::from_micros(0),
            SimTime::from_micros(0),
            5.0,
        );
        assert_eq!(blocked, ShotVerdict::Miss { rewound_us: 0 });
    }

    #[test]
    fn ring_buffer_capacity_and_monotonic_record() {
        let mut lc = LagComp::new(10_000_000).with_capacity_per_player(4);
        for i in 0..10u64 {
            lc.record(2, SimTime::from_micros(i * 10_000), player_at(i as f32));
        }
        // Only the last 4 snapshots survive: t=60ms is the oldest.
        assert!(lc.sample(2, SimTime::from_micros(50_000)).is_none());
        assert!(lc.sample(2, SimTime::from_micros(60_000)).is_some());
        // Out-of-order record is dropped, same-time record replaces.
        lc.record(2, SimTime::from_micros(10_000), player_at(99.0));
        let newest = lc.sample(2, SimTime::from_micros(90_000)).unwrap();
        assert_eq!(newest[0].shape.center().x, 9.0);
        lc.record(2, SimTime::from_micros(90_000), player_at(7.0));
        let replaced = lc.sample(2, SimTime::from_micros(90_000)).unwrap();
        assert_eq!(replaced[0].shape.center().x, 7.0);
        lc.forget(2);
        assert_eq!(lc.tracked_players(), 0);
    }
}
