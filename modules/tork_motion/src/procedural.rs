//! Procedural clips: walk / run / idle (plus turning walks)
//! generated from gait equations, so the database has real motion
//! to match against before any mocap exists. These are simple
//! sinusoidal gaits — feet swing and lift, knees bend on the swing
//! phase, arms counter-swing, the pelvis bobs twice per cycle —
//! sampled at a fixed rate with joint velocities from finite
//! differences. They are a bootstrap/demo data source, not a
//! replacement for captured animation.

use crate::pose::{Joint, Pose, Vec3};

/// Joint indices in every procedural pose.
pub mod joint {
    pub const PELVIS: usize = 0;
    pub const CHEST: usize = 1;
    pub const HEAD: usize = 2;
    pub const HAND_LEFT: usize = 3;
    pub const HAND_RIGHT: usize = 4;
    pub const KNEE_LEFT: usize = 5;
    pub const KNEE_RIGHT: usize = 6;
    pub const FOOT_LEFT: usize = 7;
    pub const FOOT_RIGHT: usize = 8;
    pub const COUNT: usize = 9;
}

/// One sampled animation clip: poses at a fixed rate, root moving
/// through the world.
#[derive(Clone, Debug)]
pub struct Clip {
    pub name: String,
    pub frames: Vec<Pose>,
    pub frame_rate: f32,
    /// Looping clips wrap trajectory look-ahead and playback.
    pub looping: bool,
}

impl Clip {
    pub fn duration(&self) -> f32 {
        if self.frame_rate > 0.0 {
            self.frames.len() as f32 / self.frame_rate
        } else {
            0.0
        }
    }

    /// Mean root speed over the clip (m/s).
    pub fn mean_speed(&self) -> f32 {
        if self.frames.is_empty() {
            return 0.0;
        }
        self.frames.iter().map(|f| f.root_velocity.length()).sum::<f32>()
            / self.frames.len() as f32
    }
}

struct GaitParams {
    speed: f32,          // m/s forward
    stride_length: f32,  // metres per full cycle (two steps)
    foot_lift: f32,
    bob: f32,
    lean: f32,           // forward lean, radians-ish offset
    arm_swing: f32,
    turn_rate: f32,      // rad/s
    breathing: f32,      // idle chest motion amplitude
}

fn gait_pose(params: &GaitParams, phase: f32, time: f32) -> (Vec<Vec3>, Vec3, f32) {
    // phase: gait cycle 0..1 (two steps). Root follows a turning
    // path: yaw integrates turn_rate, position integrates facing.
    let yaw = params.turn_rate * time;
    let root = if params.turn_rate.abs() < 1e-6 {
        Vec3::new(0.0, 0.95, params.speed * time)
    } else {
        // Circular arc: radius = speed / turn_rate.
        let r = params.speed / params.turn_rate;
        Vec3::new(
            r * (1.0 - yaw.cos()),
            0.95,
            r * yaw.sin(),
        )
    };
    let bob = (phase * std::f32::consts::TAU * 2.0).sin().abs() * params.bob;
    let root = Vec3::new(root.x, root.y + bob, root.z);

    let swing = (phase * std::f32::consts::TAU).sin();
    let swing_r = -swing;
    let half_stride = params.stride_length / 4.0;
    // Foot lifts during its swing-through (cos positive half).
    let lift_l = (phase * std::f32::consts::TAU).cos().max(0.0) * params.foot_lift;
    let lift_r = (-(phase * std::f32::consts::TAU).cos()).max(0.0) * params.foot_lift;
    let breathe = (time * 1.6).sin() * params.breathing;
    let sway = (time * 0.7).sin() * params.breathing * 0.6;

    let pelvis = Vec3::new(sway, 0.0, 0.0);
    let chest = Vec3::new(sway * 0.5, 0.45 + breathe, params.lean);
    let head = Vec3::new(sway * 0.5, 0.72 + breathe, params.lean * 1.2);
    let hand_l = Vec3::new(-0.32, -0.05 + breathe * 0.5, swing_r * params.arm_swing);
    let hand_r = Vec3::new(0.32, -0.05 + breathe * 0.5, swing * params.arm_swing);
    let foot_l = Vec3::new(-0.11, -0.95 + lift_l, swing * half_stride);
    let foot_r = Vec3::new(0.11, -0.95 + lift_r, swing_r * half_stride);
    // Knees sit between hip and foot, pushed forward when lifting.
    let knee_l = Vec3::new(-0.11, -0.48 + lift_l * 0.4, swing * half_stride * 0.55 + lift_l * 0.8);
    let knee_r = Vec3::new(0.11, -0.48 + lift_r * 0.4, swing_r * half_stride * 0.55 + lift_r * 0.8);

    (
        vec![pelvis, chest, head, hand_l, hand_r, knee_l, knee_r, foot_l, foot_r],
        root,
        yaw,
    )
}

fn build_clip(name: &str, params: GaitParams, duration: f32, frame_rate: f32) -> Clip {
    let dt = 1.0 / frame_rate;
    // Cycle frequency from speed/stride; idle uses a slow cycle.
    let cycle_hz = if params.stride_length > 0.01 {
        params.speed / params.stride_length
    } else {
        0.25
    };
    // Whole gait cycles only, so a looping clip wraps from its
    // last frame to its first without a pose pop.
    let cycles = (duration * cycle_hz).round().max(1.0);
    let count = ((cycles / cycle_hz * frame_rate).round() as usize).max(2);
    let mut raw: Vec<(Vec<Vec3>, Vec3, f32)> = Vec::with_capacity(count);
    for i in 0..count {
        let time = i as f32 * dt;
        let phase = (time * cycle_hz).fract();
        raw.push(gait_pose(&params, phase, time));
    }
    let mut frames = Vec::with_capacity(count);
    for i in 0..count {
        let (positions, root, yaw) = &raw[i];
        // Velocities by central difference, wrapping (looping).
        let prev = &raw[(i + count - 1) % count];
        let next = &raw[(i + 1) % count];
        let joints = positions
            .iter()
            .enumerate()
            .map(|(j, &position)| Joint {
                position,
                velocity: (next.0[j] - prev.0[j]) * (0.5 / dt),
            })
            .collect();
        // Root velocity: facing * speed (plus turn handled by the
        // arc); finite difference of the arc would wrap badly at
        // the loop point, so use the analytic value.
        let root_velocity = Vec3::new(yaw.sin(), 0.0, yaw.cos()) * params.speed;
        frames.push(Pose::new(joints, *root, root_velocity, *yaw));
    }
    Clip { name: name.to_string(), frames, frame_rate, looping: true }
}

/// Standing idle: breathing and sway, no travel.
pub fn idle_clip() -> Clip {
    build_clip(
        "idle",
        GaitParams {
            speed: 0.0,
            stride_length: 0.0,
            foot_lift: 0.0,
            bob: 0.0,
            lean: 0.0,
            arm_swing: 0.0,
            turn_rate: 0.0,
            breathing: 0.015,
        },
        4.0,
        30.0,
    )
}

/// Forward walk at `speed` m/s (typical 1.4).
pub fn walk_clip(speed: f32) -> Clip {
    build_clip(
        "walk",
        GaitParams {
            speed,
            stride_length: 1.4,
            foot_lift: 0.08,
            bob: 0.03,
            lean: 0.03,
            arm_swing: 0.22,
            turn_rate: 0.0,
            breathing: 0.0,
        },
        4.0,
        30.0,
    )
}

/// Walking while turning at `turn_rate` rad/s (positive = left,
/// toward +X at yaw 0 under this crate's convention).
pub fn walk_turn_clip(speed: f32, turn_rate: f32) -> Clip {
    let name = if turn_rate >= 0.0 { "walk_turn_left" } else { "walk_turn_right" };
    build_clip(
        name,
        GaitParams {
            speed,
            stride_length: 1.4,
            foot_lift: 0.08,
            bob: 0.03,
            lean: 0.03,
            arm_swing: 0.22,
            turn_rate,
            breathing: 0.0,
        },
        4.0,
        30.0,
    )
}

/// Forward run at `speed` m/s (typical 4.0): longer stride, more
/// lift, bob and lean than the walk.
pub fn run_clip(speed: f32) -> Clip {
    build_clip(
        "run",
        GaitParams {
            speed,
            stride_length: 2.6,
            foot_lift: 0.22,
            bob: 0.07,
            lean: 0.12,
            arm_swing: 0.4,
            turn_rate: 0.0,
            breathing: 0.0,
        },
        4.0,
        30.0,
    )
}

/// The standard bootstrap set: idle, walk, both turning walks, run.
pub fn standard_clips() -> Vec<Clip> {
    vec![
        idle_clip(),
        walk_clip(1.4),
        walk_turn_clip(1.2, 0.9),
        walk_turn_clip(1.2, -0.9),
        run_clip(4.0),
    ]
}
