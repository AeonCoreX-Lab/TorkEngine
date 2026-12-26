//! Debris simulation with collateral damage and a budgeter/LOD
//! pool.
//!
//! Destruction throws chunks. Chunks are ballistic points with
//! mass and radius: they fall, bounce once or twice, settle, and
//! hurt whatever they land on or fly through (collateral damage
//! scaled by mass × impact speed, with distance falloff).
//!
//! A big collapse can request thousands of chunks; the pool keeps
//! that bounded:
//!
//! * **Budget** — at most `budget` live pieces. Over budget, the
//!   smallest pieces go first: small ones expire outright, large
//!   ones merge into the static set (they become permanent
//!   scenery/cover instead of simulated bodies).
//! * **Lifetime** — small debris (radius < 0.15 m) expires after a
//!   few seconds even mid-flight; medium debris after ~15 s;
//!   large debris never expires, it merges to static once settled.
//! * **LOD** — by distance to the camera: full integration near,
//!   quarter-rate integration mid-range (dt accumulates, so the
//!   trajectory is the same, just coarser), and culled far away
//!   (age only; the piece is snapped to rest). LOD never changes
//!   collateral outcomes near players, where the camera is.
//!
//! Everything iterates in id order and burst spawning uses a
//! seeded LCG, so a given seed + spawn sequence is deterministic.

use crate::vec3::Vec3;
use std::collections::BTreeMap;

pub const GRAVITY: f32 = 9.81;
/// Radius below which debris is "small" (expires quickly).
pub const SMALL_RADIUS: f32 = 0.15;
/// Radius at/above which settled debris merges into static cover.
pub const LARGE_RADIUS: f32 = 0.35;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DebrisState {
    Flying,
    Settled,
    /// Merged into the static set; no longer simulated.
    StaticMerged,
    Expired,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LodTier {
    Full,
    Reduced,
    Culled,
}

impl LodTier {
    pub fn from_distance(distance: f32) -> Self {
        if distance < 30.0 {
            LodTier::Full
        } else if distance < 80.0 {
            LodTier::Reduced
        } else {
            LodTier::Culled
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Debris {
    pub id: u64,
    pub position: Vec3,
    pub velocity: Vec3,
    pub mass: f32,
    pub radius: f32,
    pub age: f32,
    pub state: DebrisState,
    pub lod: LodTier,
    settled_for: f32,
    pending_dt: f32,
    hit_targets: Vec<u32>,
}

impl Debris {
    pub fn ttl(&self) -> f32 {
        if self.radius < SMALL_RADIUS {
            4.0
        } else if self.radius < LARGE_RADIUS {
            15.0
        } else {
            f32::INFINITY
        }
    }

    pub fn is_large(&self) -> bool {
        self.radius >= LARGE_RADIUS
    }
}

/// Something debris can hurt (a soldier, a vehicle, a part).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CollateralTarget {
    pub id: u32,
    pub position: Vec3,
    pub radius: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DebrisEvent {
    /// A piece hurt a target. Damage is raw points for the
    /// caller's damage model.
    Collateral {
        debris: u64,
        target: u32,
        damage: f32,
    },
    /// Small/medium piece removed by lifetime or budget.
    Expired { debris: u64 },
    /// Large settled piece merged into static scenery/cover.
    MergedStatic { debris: u64, position: Vec3, radius: f32 },
    /// Piece came to rest (still simulated until expiry/merge).
    Settled { debris: u64 },
}

#[derive(Clone, Debug)]
pub struct DebrisPool {
    pieces: BTreeMap<u64, Debris>,
    static_pieces: Vec<Debris>,
    next_id: u64,
    pub budget: usize,
    tick_count: u64,
}

impl Default for DebrisPool {
    fn default() -> Self {
        Self::new(512)
    }
}

impl DebrisPool {
    pub fn new(budget: usize) -> Self {
        Self {
            pieces: BTreeMap::new(),
            static_pieces: Vec::new(),
            next_id: 1,
            budget: budget.max(1),
            tick_count: 0,
        }
    }

    pub fn live_count(&self) -> usize {
        self.pieces.len()
    }

    pub fn static_count(&self) -> usize {
        self.static_pieces.len()
    }

    pub fn static_pieces(&self) -> &[Debris] {
        &self.static_pieces
    }

    pub fn get(&self, id: u64) -> Option<&Debris> {
        self.pieces.get(&id)
    }

    /// Spawn one chunk. Enforces the budget immediately; returns
    /// the new id plus any budget eviction events.
    pub fn spawn(
        &mut self,
        position: Vec3,
        velocity: Vec3,
        mass: f32,
        radius: f32,
    ) -> (u64, Vec<DebrisEvent>) {
        let id = self.next_id;
        self.next_id += 1;
        self.pieces.insert(
            id,
            Debris {
                id,
                position,
                velocity,
                mass: mass.max(0.01),
                radius: radius.max(0.01),
                age: 0.0,
                state: DebrisState::Flying,
                lod: LodTier::Full,
                settled_for: 0.0,
                pending_dt: 0.0,
                hit_targets: Vec::new(),
            },
        );
        let events = self.enforce_budget();
        (id, events)
    }

    /// Spawn a deterministic burst (explosion/collapse shower).
    /// Same seed + parameters = same chunks, every client.
    pub fn spawn_burst(
        &mut self,
        origin: Vec3,
        count: usize,
        power: f32,
        seed: u64,
    ) -> Vec<DebrisEvent> {
        let mut state = seed ^ 0xA076_1D64_78BD_642F;
        let mut next = move || {
            // SplitMix64 — small, fast, deterministic.
            state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
        };
        let mut events = Vec::new();
        for _ in 0..count {
            let angle = next() * std::f32::consts::TAU;
            let up = 0.35 + next() * 0.9;
            let speed = power * (0.4 + next() * 0.9);
            let vel = Vec3::new(angle.cos(), up, angle.sin()).normalized() * speed;
            let radius = 0.05 + next() * 0.45;
            let mass = radius * radius * radius * 4_000.0;
            let (_, ev) = self.spawn(origin, vel, mass, radius);
            events.extend(ev);
        }
        events
    }

    /// Over budget: evict smallest first. Small pieces expire;
    /// large pieces merge to static (they are cover, not trash).
    fn enforce_budget(&mut self) -> Vec<DebrisEvent> {
        let mut events = Vec::new();
        while self.pieces.len() > self.budget {
            let victim = self
                .pieces
                .values()
                .min_by(|a, b| {
                    a.radius
                        .partial_cmp(&b.radius)
                        .unwrap_or(std::cmp::Ordering::Equal)
                        .then(a.id.cmp(&b.id))
                })
                .map(|d| d.id);
            let Some(victim) = victim else { break };
            if let Some(mut piece) = self.pieces.remove(&victim) {
                if piece.is_large() {
                    piece.state = DebrisState::StaticMerged;
                    events.push(DebrisEvent::MergedStatic {
                        debris: piece.id,
                        position: piece.position,
                        radius: piece.radius,
                    });
                    self.static_pieces.push(piece);
                } else {
                    events.push(DebrisEvent::Expired { debris: victim });
                }
            }
        }
        events
    }

    /// Advance the pool. `ground_y` is a flat ground height (the
    /// caller with real terrain runs one pool per area or feeds
    /// pieces already near their landing height — see README
    /// limits). Collateral is checked against `targets`.
    pub fn tick(
        &mut self,
        dt: f32,
        camera: Vec3,
        ground_y: f32,
        targets: &[CollateralTarget],
    ) -> Vec<DebrisEvent> {
        let mut events = Vec::new();
        if dt <= 0.0 {
            return events;
        }
        self.tick_count += 1;

        let ids: Vec<u64> = self.pieces.keys().copied().collect();
        for id in ids {
            let Some(piece) = self.pieces.get_mut(&id) else {
                continue;
            };
            piece.age += dt;
            piece.lod = LodTier::from_distance(piece.position.distance(camera));

            // Lifetime expiry (large pieces are exempt; they merge).
            if piece.age >= piece.ttl() {
                events.push(DebrisEvent::Expired { debris: id });
                self.pieces.remove(&id);
                continue;
            }

            // Settled large pieces merge into static cover.
            if piece.state == DebrisState::Settled {
                piece.settled_for += dt;
                if piece.is_large() && piece.settled_for >= 1.0 {
                    let mut done = self.pieces.remove(&id).expect("present");
                    done.state = DebrisState::StaticMerged;
                    events.push(DebrisEvent::MergedStatic {
                        debris: id,
                        position: done.position,
                        radius: done.radius,
                    });
                    self.static_pieces.push(done);
                }
                continue;
            }

            // LOD gating: reduced integrates every 4th tick with
            // accumulated dt; culled only ages (snapped to rest
            // below if it was flying, so it cannot hang in air
            // forever when the camera returns).
            let step_dt = match piece.lod {
                LodTier::Full => dt,
                LodTier::Reduced => {
                    piece.pending_dt += dt;
                    if self.tick_count % 4 != 0 {
                        continue;
                    }
                    let d = piece.pending_dt;
                    piece.pending_dt = 0.0;
                    d
                }
                LodTier::Culled => {
                    if piece.state == DebrisState::Flying {
                        piece.position.y = ground_y + piece.radius;
                        piece.velocity = Vec3::ZERO;
                        piece.state = DebrisState::Settled;
                        events.push(DebrisEvent::Settled { debris: id });
                    }
                    continue;
                }
            };

            // Ballistic integration.
            piece.velocity.y -= GRAVITY * step_dt;
            piece.position = piece.position + piece.velocity * step_dt;
            let speed = piece.velocity.length();

            // Flying collateral: fast chunk through a target.
            if speed > 5.0 {
                for target in targets {
                    if piece.hit_targets.contains(&target.id) {
                        continue;
                    }
                    let reach = target.radius + piece.radius;
                    if piece.position.distance(target.position) <= reach {
                        let damage = (piece.mass * speed * 0.08).clamp(1.0, 120.0);
                        piece.hit_targets.push(target.id);
                        piece.velocity = piece.velocity * 0.4;
                        events.push(DebrisEvent::Collateral {
                            debris: id,
                            target: target.id,
                            damage,
                        });
                    }
                }
            }

            // Ground contact.
            let floor = ground_y + piece.radius;
            if piece.position.y <= floor {
                piece.position.y = floor;
                let impact = piece.velocity.y.abs();
                if impact > 4.0 {
                    // Landing collateral: shock radius grows with
                    // chunk size; damage falls off with distance.
                    let shock = piece.radius * 3.0 + 0.6;
                    for target in targets {
                        let d = piece.position.distance(target.position);
                        if d <= shock + target.radius {
                            let falloff = 1.0 - (d / (shock + target.radius)).clamp(0.0, 1.0);
                            let damage =
                                (piece.mass * impact * 0.06 * (0.35 + 0.65 * falloff))
                                    .clamp(1.0, 150.0);
                            events.push(DebrisEvent::Collateral {
                                debris: id,
                                target: target.id,
                                damage,
                            });
                        }
                    }
                }
                if impact > 6.0 {
                    piece.velocity.y = impact * 0.3;
                    piece.velocity.x *= 0.6;
                    piece.velocity.z *= 0.6;
                } else {
                    piece.velocity = Vec3::ZERO;
                    piece.state = DebrisState::Settled;
                    piece.settled_for = 0.0;
                    events.push(DebrisEvent::Settled { debris: id });
                }
            }
        }

        events.extend(self.enforce_budget());
        events
    }
}
