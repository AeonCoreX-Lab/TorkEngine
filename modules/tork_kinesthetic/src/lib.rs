//! tork_kinesthetic — kinesthetic soldier interactions.
//!
//! The close-quarters infantry layer of a tactical shooter as
//! pure deterministic logic: state machines and solvers the
//! animation, movement and networking layers read from. This
//! crate owns no skeleton, no character controller and no socket.
//!
//! * [`revive`] — drag-revive state machine (grab → drag →
//!   channel, with bleed-out, interrupt and grip-loss rules; the
//!   channel runs at half rate while dragging, full rate rooted)
//!   plus IK hand attachment targets on the victim's shoulder
//!   straps and an analytic two-bone IK solver for the arms.
//! * [`mount`] — weapon mounting solver over a cover-raycast
//!   abstraction: ledge rests scored by height/flatness with a
//!   measured yaw arc, bipod classification for low ledges, and a
//!   wall-edge mount fallback. A box raycaster is included.
//! * [`locomotion`] — crouch-sprint and combat-roll states with a
//!   stamina economy: locked roll direction, mid-roll evasion
//!   window, capsule heights, noise factors, exhaustion
//!   hysteresis.
//! * [`hitch`] — vehicle hitch-riding in vehicle-local space:
//!   parent-transform compose so the rider inherits hull motion
//!   exactly, local-space network snapshots with centimetre-
//!   quantised delta encoding against a baseline, and local-space
//!   interpolation composed with the current hull transform so
//!   the rider never lags the vehicle.
//!
//! Honest limits: revive/mount/locomotion are rules and targets,
//! not animation — blending, foot IK, weapon sway curves and
//! hit reactions live in the animation layer. Mounting probes a
//! handful of fixed rays, so thin or sloped cover can be missed;
//! it does not do lean/peek. Hitch-riding is a rigid attachment
//! (no suspension bob, no ragdoll-on-impact, seat collision is
//! the caller's), and the delta encoding is a pose delta, not a
//! transport: ack/baseline management belongs to the net layer.
//! CPU reference logic only; editor/GDExtension wiring is queued,
//! not present.

pub mod hitch;
pub mod locomotion;
pub mod mount;
pub mod revive;
pub mod vec3;

pub use hitch::{
    apply_delta, encode_delta, HitchDelta, HitchInterpolator, HitchRide, HitchSnapshot,
};
pub use locomotion::{LocoConfig, LocoEvent, LocoInput, LocoState, Locomotion};
pub use mount::{
    solve_mount, AabbCover, CoverRaycast, MountKind, MountRequest, MountSolution, RayHit,
};
pub use revive::{
    hand_targets, solve_two_bone, DragRevive, HandTargets, ReviveConfig, ReviveEvent,
    ReviveInput, ReviveState,
};
pub use vec3::{lerp_angle, wrap_angle, Quat, Transform, Vec3};
