//! Drag-revive: grab a downed teammate, drag them to cover, then
//! channel the revive — plus the IK hand targets that sell it.
//!
//! State machine (one instance per rescuer↔victim pair):
//!
//! ```text
//! Idle --start_grab--> Grabbing --(grab_time)--> Dragging
//! Dragging --(stop + hold revive)--> Reviving --(progress 1)--> Completed
//! Reviving --(move)--> Dragging        (progress kept, decays)
//! Reviving --(heavy damage)--> Interrupted --(cooldown)--> Dragging
//! Dragging --release--> Idle           (victim left where dropped)
//! any active state --(bleed-out hits 0)--> Failed
//! ```
//!
//! Design rules baked in: bleed-out drains at half rate while
//! being dragged (dragging is worth doing), pauses during the
//! revive channel, and the rescuer is slow while dragging and
//! rooted while reviving — the tactical trade is the point.
//!
//! IK: [`hand_targets`] computes where the rescuer's hands grip
//! the victim's vest/shoulder straps and elbow pole hints, and
//! [`solve_two_bone`] is the analytic two-bone IK that turns a
//! shoulder + hand target + pole into an elbow position for the
//! animation layer. Grip validity is a reach check: drag too far
//! apart (victim snagged) and the grip breaks.

use crate::vec3::{Transform, Vec3};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReviveConfig {
    /// Seconds to get hands on the victim.
    pub grab_time: f32,
    /// Seconds of channel to complete the revive.
    pub revive_time: f32,
    /// Victim bleed-out budget in seconds (full-rate drain).
    pub bleedout_time: f32,
    /// Rescuer speed multiplier while dragging.
    pub drag_speed_factor: f32,
    /// Max rescuer↔victim distance to start a grab, metres.
    pub max_grab_distance: f32,
    /// Damage in one tick that interrupts the channel.
    pub interrupt_damage: f32,
    /// Seconds locked out after an interrupt.
    pub interrupt_cooldown: f32,
}

impl Default for ReviveConfig {
    fn default() -> Self {
        Self {
            grab_time: 0.6,
            revive_time: 5.0,
            bleedout_time: 60.0,
            drag_speed_factor: 0.45,
            max_grab_distance: 2.2,
            interrupt_damage: 25.0,
            interrupt_cooldown: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviveState {
    Idle,
    Grabbing,
    Dragging,
    Reviving,
    Interrupted,
    Completed,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviveEvent {
    GrabStarted,
    /// Hands attached; dragging can begin.
    Grabbed,
    Released,
    ReviveStarted,
    /// Channel broken by movement; back to dragging.
    RevivePaused,
    /// Channel broken by damage; cooldown before resuming.
    Interrupted,
    Completed,
    /// Victim bled out.
    Failed,
    /// Victim snagged too far away; grip lost.
    GripLost,
}

/// Per-tick inputs from the game layer.
#[derive(Clone, Copy, Debug, Default)]
pub struct ReviveInput {
    /// Rescuer is trying to move this tick.
    pub moving: bool,
    /// Rescuer holds the revive key.
    pub wants_revive: bool,
    /// Rescuer lets go.
    pub release: bool,
    /// Damage the rescuer took this tick.
    pub damage_taken: f32,
    /// Current rescuer↔victim distance, metres (grip check).
    pub separation: f32,
}

#[derive(Clone, Debug)]
pub struct DragRevive {
    pub config: ReviveConfig,
    state: ReviveState,
    state_time: f32,
    progress: f32,
    bleedout_remaining: f32,
}

impl DragRevive {
    pub fn new(config: ReviveConfig) -> Self {
        Self {
            bleedout_remaining: config.bleedout_time,
            config,
            state: ReviveState::Idle,
            state_time: 0.0,
            progress: 0.0,
        }
    }

    pub fn state(&self) -> ReviveState {
        self.state
    }

    /// Revive channel progress, 0..1.
    pub fn progress(&self) -> f32 {
        self.progress
    }

    pub fn bleedout_remaining(&self) -> f32 {
        self.bleedout_remaining
    }

    pub fn is_active(&self) -> bool {
        matches!(
            self.state,
            ReviveState::Grabbing
                | ReviveState::Dragging
                | ReviveState::Reviving
                | ReviveState::Interrupted
        )
    }

    /// Rescuer movement multiplier in the current state.
    pub fn speed_factor(&self) -> f32 {
        match self.state {
            ReviveState::Grabbing => 0.2,
            ReviveState::Dragging => self.config.drag_speed_factor,
            ReviveState::Reviving | ReviveState::Interrupted => 0.0,
            _ => 1.0,
        }
    }

    /// Try to start grabbing. Fails (returns `None`) unless idle
    /// and within reach.
    pub fn start_grab(&mut self, distance: f32) -> Option<ReviveEvent> {
        if self.state != ReviveState::Idle || distance > self.config.max_grab_distance {
            return None;
        }
        self.state = ReviveState::Grabbing;
        self.state_time = 0.0;
        Some(ReviveEvent::GrabStarted)
    }

    fn set_state(&mut self, state: ReviveState) {
        self.state = state;
        self.state_time = 0.0;
    }

    pub fn tick(&mut self, dt: f32, input: ReviveInput) -> Vec<ReviveEvent> {
        let mut events = Vec::new();
        if dt <= 0.0 || matches!(self.state, ReviveState::Completed | ReviveState::Failed) {
            return events;
        }
        self.state_time += dt;

        // Bleed-out: full rate idle/grabbing, half while dragging,
        // paused during the channel and its interrupt cooldown.
        if self.state != ReviveState::Idle {
            let drain = match self.state {
                ReviveState::Dragging => 0.5,
                ReviveState::Reviving | ReviveState::Interrupted => 0.0,
                _ => 1.0,
            };
            self.bleedout_remaining -= dt * drain;
            if self.bleedout_remaining <= 0.0 {
                self.bleedout_remaining = 0.0;
                self.set_state(ReviveState::Failed);
                events.push(ReviveEvent::Failed);
                return events;
            }
        }

        // Grip check: victim snagged on geometry while dragging.
        if matches!(self.state, ReviveState::Dragging | ReviveState::Reviving)
            && input.separation > self.config.max_grab_distance * 1.6
        {
            self.set_state(ReviveState::Idle);
            events.push(ReviveEvent::GripLost);
            return events;
        }

        match self.state {
            ReviveState::Idle | ReviveState::Completed | ReviveState::Failed => {}
            ReviveState::Grabbing => {
                if input.release {
                    self.set_state(ReviveState::Idle);
                    events.push(ReviveEvent::Released);
                } else if self.state_time >= self.config.grab_time {
                    self.set_state(ReviveState::Dragging);
                    events.push(ReviveEvent::Grabbed);
                }
            }
            ReviveState::Dragging => {
                if input.release {
                    self.set_state(ReviveState::Idle);
                    events.push(ReviveEvent::Released);
                } else if input.wants_revive && !input.moving {
                    self.set_state(ReviveState::Reviving);
                    events.push(ReviveEvent::ReviveStarted);
                } else if input.wants_revive && input.moving {
                    // Drag-revive proper: the channel runs at half
                    // rate while moving, so dragging to cover and
                    // reviving are one action, not two. Standing
                    // still (Reviving) is still twice as fast —
                    // the speed/safety trade stays.
                    self.progress += dt / self.config.revive_time.max(f32::EPSILON) * 0.5;
                    if self.progress >= 1.0 {
                        self.progress = 1.0;
                        self.set_state(ReviveState::Completed);
                        events.push(ReviveEvent::Completed);
                    }
                } else {
                    // Not reviving at all: progress decays slowly
                    // so parking a half-revive is not free.
                    self.progress = (self.progress - dt * 0.02).max(0.0);
                }
            }
            ReviveState::Reviving => {
                if input.damage_taken >= self.config.interrupt_damage {
                    self.progress *= 0.5;
                    self.set_state(ReviveState::Interrupted);
                    events.push(ReviveEvent::Interrupted);
                } else if input.moving || input.release {
                    self.set_state(ReviveState::Dragging);
                    events.push(ReviveEvent::RevivePaused);
                } else {
                    self.progress += dt / self.config.revive_time.max(f32::EPSILON);
                    if self.progress >= 1.0 {
                        self.progress = 1.0;
                        self.set_state(ReviveState::Completed);
                        events.push(ReviveEvent::Completed);
                    }
                }
            }
            ReviveState::Interrupted => {
                if self.state_time >= self.config.interrupt_cooldown {
                    self.set_state(ReviveState::Dragging);
                }
            }
        }
        events
    }
}

/// Where the rescuer's hands and elbows should be, for arm IK.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HandTargets {
    pub left_hand: Vec3,
    pub right_hand: Vec3,
    pub left_elbow_hint: Vec3,
    pub right_elbow_hint: Vec3,
    /// False when the victim is beyond arm reach (grip breaking).
    pub grip_valid: bool,
    /// Chest-to-chest distance / arm reach; > 1 means overstretch.
    pub stretch: f32,
}

/// Arm reach used for the grip check, metres.
pub const ARM_REACH: f32 = 0.78;

/// Hand targets for dragging: hands grip the victim's shoulder
/// straps (chest ± side), elbows point down-and-out from the
/// rescuer. `rescuer` is the rescuer's chest transform,
/// `victim_chest` the victim's chest position; the victim's
/// shoulder axis is taken from the rescuer's facing (a dragged
/// body aligns behind the drag direction).
pub fn hand_targets(rescuer: &Transform, victim_chest: Vec3) -> HandTargets {
    let side = rescuer.transform_direction(Vec3::new(1.0, 0.0, 0.0)).normalized();
    let strap = 0.21; // half shoulder width at the vest strap
    let left_hand = victim_chest - side * strap + Vec3::UP * 0.04;
    let right_hand = victim_chest + side * strap + Vec3::UP * 0.04;
    let elbow_out = 0.48;
    let left_elbow_hint = rescuer.position - side * elbow_out - Vec3::UP * 0.35;
    let right_elbow_hint = rescuer.position + side * elbow_out - Vec3::UP * 0.35;
    let stretch = rescuer.position.distance(victim_chest) / ARM_REACH;
    HandTargets {
        left_hand,
        right_hand,
        left_elbow_hint,
        right_elbow_hint,
        grip_valid: stretch <= 1.15,
        stretch,
    }
}

/// Analytic two-bone IK: given shoulder `root`, hand `target`,
/// upper/forearm lengths and a pole (elbow hint) point, returns
/// the elbow position. Targets beyond reach are clamped to full
/// extension toward the target; targets closer than
/// `|upper - fore|` are clamped outward. The elbow always lies
/// in the plane through root, target and pole.
pub fn solve_two_bone(
    root: Vec3,
    target: Vec3,
    upper_len: f32,
    fore_len: f32,
    pole: Vec3,
) -> Vec3 {
    let to_target = target - root;
    let dist = to_target.length();
    if dist <= f32::EPSILON || upper_len <= 0.0 || fore_len <= 0.0 {
        return root;
    }
    let dir = to_target * (1.0 / dist);
    let reach = (upper_len + fore_len) * 0.999;
    let min_reach = (upper_len - fore_len).abs() * 1.001 + 0.001;
    let d = dist.clamp(min_reach, reach);
    // Law of cosines: distance from root to the elbow's projection
    // on the root->target axis, and its height off that axis.
    let a = (upper_len * upper_len - fore_len * fore_len + d * d) / (2.0 * d);
    let h = (upper_len * upper_len - a * a).max(0.0).sqrt();
    // Bend direction: pole projected perpendicular to the axis.
    let to_pole = pole - root;
    let perp = to_pole - dir * to_pole.dot(dir);
    let bend = if perp.length() <= f32::EPSILON {
        // Pole on the axis: bend downward as a sane default.
        let down = Vec3::new(0.0, -1.0, 0.0);
        (down - dir * down.dot(dir)).normalized()
    } else {
        perp.normalized()
    };
    root + dir * a + bend * h
}
