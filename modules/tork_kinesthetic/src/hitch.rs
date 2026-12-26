//! Vehicle hitch-riding: sit on / hang off a moving vehicle and
//! stay glued to it, locally and over the network.
//!
//! The rider's pose is stored in **vehicle-local space** (offset +
//! yaw relative to the hull). Every frame the world pose is
//! `vehicle_world ∘ local`, so the rider inherits hull motion
//! exactly — no lag, no rubber-banding behind a fast vehicle, no
//! physics constraint fighting the character controller.
//!
//! Networking follows the same trick: snapshots carry the *local*
//! pose, delta-encoded against a baseline (centimetre-quantised
//! position, milliradian yaw). A rider shifting on the hull is a
//! few bytes; the vehicle's own transform (already replicated for
//! the vehicle) does the heavy lifting. Interpolation also happens
//! in local space and is composed with the *current* vehicle
//! transform, so hull motion is never interpolated twice.

use crate::vec3::{lerp_angle, wrap_angle, Quat, Transform, Vec3};

/// A rider attached to a vehicle hull.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HitchRide {
    pub vehicle_id: u32,
    /// Seat / handhold index on the vehicle (game-defined).
    pub seat: u8,
    /// Rider position in vehicle-local space.
    pub local_pos: Vec3,
    /// Rider yaw relative to the hull, radians.
    pub local_yaw: f32,
    pub attached: bool,
}

impl HitchRide {
    /// Attach at the rider's current world pose: the local offset
    /// is whatever it takes to keep the rider exactly where they
    /// are relative to the hull.
    pub fn attach(
        vehicle_id: u32,
        seat: u8,
        vehicle_world: &Transform,
        rider_world_pos: Vec3,
        rider_world_yaw: f32,
    ) -> Self {
        Self {
            vehicle_id,
            seat,
            local_pos: vehicle_world.to_local(rider_world_pos),
            local_yaw: wrap_angle(rider_world_yaw - vehicle_world.rotation.to_yaw()),
            attached: true,
        }
    }

    /// Attach at a designed seat offset (local space).
    pub fn attach_at_seat(
        vehicle_id: u32,
        seat: u8,
        local_pos: Vec3,
        local_yaw: f32,
    ) -> Self {
        Self {
            vehicle_id,
            seat,
            local_pos,
            local_yaw: wrap_angle(local_yaw),
            attached: true,
        }
    }

    /// World transform of the rider for the vehicle's current
    /// world transform: parent ∘ local.
    pub fn world_transform(&self, vehicle_world: &Transform) -> Transform {
        vehicle_world.compose(&Transform::new(
            self.local_pos,
            Quat::from_yaw(self.local_yaw),
        ))
    }

    pub fn world_yaw(&self, vehicle_world: &Transform) -> f32 {
        wrap_angle(vehicle_world.rotation.to_yaw() + self.local_yaw)
    }

    /// Move around on the hull (shuffle to another handhold):
    /// adjusts the local offset, clamped to a radius around the
    /// seat anchor so riders cannot wander through the vehicle.
    pub fn shuffle(&mut self, local_delta: Vec3, anchor: Vec3, max_radius: f32) {
        if !self.attached {
            return;
        }
        let wanted = self.local_pos + local_delta;
        let from_anchor = wanted - anchor;
        let dist = from_anchor.length();
        self.local_pos = if dist > max_radius && dist > f32::EPSILON {
            anchor + from_anchor * (max_radius / dist)
        } else {
            wanted
        };
    }

    /// Detach: returns the rider's world transform and the
    /// velocity they leave with (vehicle velocity plus an optional
    /// push-off), so jumping off a moving hull feels right.
    pub fn detach(
        &mut self,
        vehicle_world: &Transform,
        vehicle_velocity: Vec3,
        push_off: Vec3,
    ) -> (Transform, Vec3) {
        self.attached = false;
        (
            self.world_transform(vehicle_world),
            vehicle_velocity + push_off,
        )
    }

    pub fn snapshot(&self, tick: u32) -> HitchSnapshot {
        HitchSnapshot {
            tick,
            vehicle_id: self.vehicle_id,
            seat: self.seat,
            local_pos: self.local_pos,
            local_yaw: self.local_yaw,
        }
    }
}

/// Replicated rider state at one tick — local space only.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HitchSnapshot {
    pub tick: u32,
    pub vehicle_id: u32,
    pub seat: u8,
    pub local_pos: Vec3,
    pub local_yaw: f32,
}

/// Delta against a baseline snapshot: centimetre position deltas
/// and milliradian yaw delta. Reconstruction error is at most
/// 0.5 cm / 0.5 mrad — invisible on a hull.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HitchDelta {
    pub tick: u32,
    pub dpos_cm: [i32; 3],
    pub dyaw_mrad: i32,
    /// Present only when the seat changed.
    pub seat: Option<u8>,
}

fn quantise_cm(v: f32) -> i32 {
    (v * 100.0).round() as i32
}

/// Encode `current` against `baseline`. Returns `None` when the
/// rider changed vehicle — that needs a full snapshot, a delta
/// across hulls is meaningless.
pub fn encode_delta(baseline: &HitchSnapshot, current: &HitchSnapshot) -> Option<HitchDelta> {
    if baseline.vehicle_id != current.vehicle_id {
        return None;
    }
    Some(HitchDelta {
        tick: current.tick,
        dpos_cm: [
            quantise_cm(current.local_pos.x) - quantise_cm(baseline.local_pos.x),
            quantise_cm(current.local_pos.y) - quantise_cm(baseline.local_pos.y),
            quantise_cm(current.local_pos.z) - quantise_cm(baseline.local_pos.z),
        ],
        dyaw_mrad: (wrap_angle(current.local_yaw - baseline.local_yaw) * 1000.0).round() as i32,
        seat: if current.seat != baseline.seat {
            Some(current.seat)
        } else {
            None
        },
    })
}

/// Reconstruct a snapshot from a baseline + delta. The baseline
/// is quantised the same way the encoder quantised it, so encoder
/// and decoder agree exactly on the reconstructed pose.
pub fn apply_delta(baseline: &HitchSnapshot, delta: &HitchDelta) -> HitchSnapshot {
    let base_cm = [
        quantise_cm(baseline.local_pos.x),
        quantise_cm(baseline.local_pos.y),
        quantise_cm(baseline.local_pos.z),
    ];
    HitchSnapshot {
        tick: delta.tick,
        vehicle_id: baseline.vehicle_id,
        seat: delta.seat.unwrap_or(baseline.seat),
        local_pos: Vec3::new(
            (base_cm[0] + delta.dpos_cm[0]) as f32 / 100.0,
            (base_cm[1] + delta.dpos_cm[1]) as f32 / 100.0,
            (base_cm[2] + delta.dpos_cm[2]) as f32 / 100.0,
        ),
        local_yaw: wrap_angle(baseline.local_yaw + delta.dyaw_mrad as f32 / 1000.0),
    }
}

/// Interpolates between two local-space snapshots and composes
/// with the vehicle's *current* world transform. Hull motion is
/// applied once, at render time — the rider never lags the hull
/// by an interpolation buffer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HitchInterpolator {
    pub prev: HitchSnapshot,
    pub next: HitchSnapshot,
}

impl HitchInterpolator {
    pub fn new(prev: HitchSnapshot, next: HitchSnapshot) -> Self {
        Self { prev, next }
    }

    /// Interpolated local pose at `alpha` (0 = prev, 1 = next).
    /// If the snapshots are on different vehicles, snaps to next
    /// (a vehicle change is a teleport, not a blend).
    pub fn local_pose(&self, alpha: f32) -> (Vec3, f32) {
        if self.prev.vehicle_id != self.next.vehicle_id {
            return (self.next.local_pos, self.next.local_yaw);
        }
        (
            self.prev.local_pos.lerp(self.next.local_pos, alpha),
            lerp_angle(self.prev.local_yaw, self.next.local_yaw, alpha),
        )
    }

    /// World pose: interpolated local ∘ current vehicle world.
    pub fn world_pose(&self, alpha: f32, vehicle_world: &Transform) -> Transform {
        let (local_pos, local_yaw) = self.local_pose(alpha);
        vehicle_world.compose(&Transform::new(local_pos, Quat::from_yaw(local_yaw)))
    }
}
