//! XPBD articulated-body solver + character world.
//!
//! Deterministic, sub-stepped (default 10 substeps at 60 Hz =
//! 600 Hz constraint rate): integrate, apply muscle torques,
//! project joint-anchor / joint-limit / contact constraints,
//! derive velocities from positions. Same inputs always produce
//! the same outputs — no RNG, no wall clock, fixed iteration
//! order — so replays and rollback stay exact.
//!
//! Collision world is deliberately small: a ground plane plus
//! sphere/box obstacles supplied by the host. General scene
//! physics (vehicles, stacks, destruction) stays Jolt's job;
//! ARSA is the default *character* physics alongside it. In
//! host-motor mode the same brain emits joint motor targets for
//! Jolt bodies instead of simulating standalone.

use crate::balance::{self, Balance};
use crate::brain::{Brain, BrainInput, CharacterState};
use crate::math::{Quat, Vec3};
use crate::muscle::Muscle;
use crate::rig::{build_rig, BodyProfile, Bone, JointKind, Segment, BONE_COUNT};

#[derive(Clone, Copy, Debug)]
pub struct ArsaConfig {
    pub gravity: f32,
    pub substeps: u32,
    pub constraint_iterations: u32,
    /// Selective distal self-collision (arms/hands vs torso).
    pub self_collision: bool,
    pub ground_friction: f32,
    pub linear_damping: f32,
    pub angular_damping: f32,
}

impl Default for ArsaConfig {
    fn default() -> Self {
        Self {
            gravity: 9.81,
            substeps: 10,
            constraint_iterations: 2,
            self_collision: true,
            ground_friction: 0.9,
            linear_damping: 0.06,
            angular_damping: 0.18,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Obstacle {
    Sphere { center: Vec3, radius: f32 },
    /// Axis-aligned box.
    Box { min: Vec3, max: Vec3 },
}

#[derive(Clone, Copy, Debug)]
struct Body {
    pos: Vec3,
    prev_pos: Vec3,
    vel: Vec3,
    quat: Quat,
    prev_quat: Quat,
    ang_vel: Vec3,
    inv_mass: f32,
    inv_inertia: f32,
    grounded: bool,
}

/// Joint motor target for host-physics mode (Jolt bodies driven
/// by ARSA muscles/brain instead of the standalone solver).
#[derive(Clone, Copy, Debug)]
pub struct MotorTarget {
    pub bone: Bone,
    pub target: Quat,
    pub kp: f32,
    pub kd: f32,
    pub max_torque: f32,
}

pub struct ArsaCharacter {
    pub profile: BodyProfile,
    pub config: ArsaConfig,
    segments: [Segment; BONE_COUNT],
    bodies: [Body; BONE_COUNT],
    muscles: [Muscle; BONE_COUNT],
    /// Target world orientations (animation pose / brain output).
    targets: [Quat; BONE_COUNT],
    brain: Brain,
    obstacles: Vec<Obstacle>,
    origin: Vec3,
    total_mass: f32,
    standing_com_height: f32,
    last_balance: Option<Balance>,
    balance_accel: Vec3,
    step_foot: Option<(Bone, Vec3)>,
}

impl ArsaCharacter {
    /// Spawn standing at `origin` (ground point under pelvis).
    pub fn new(profile: BodyProfile, config: ArsaConfig, origin: Vec3) -> Self {
        let profile = profile.clamped();
        let segments = build_rig(profile);
        let bodies = std::array::from_fn(|i| {
            let pos = origin + segments[i].rest_pos;
            Body {
                pos,
                prev_pos: pos,
                vel: Vec3::ZERO,
                quat: Quat::IDENTITY,
                prev_quat: Quat::IDENTITY,
                ang_vel: Vec3::ZERO,
                inv_mass: 1.0 / segments[i].mass,
                inv_inertia: 1.0 / segments[i].inertia,
                grounded: false,
            }
        });
        let muscles = std::array::from_fn(|i| {
            Muscle::for_bone(segments[i].bone, profile.mass_kg, profile.muscle)
        });
        let total_mass: f32 = segments.iter().map(|s| s.mass).sum();
        let standing_com_height = segments
            .iter()
            .map(|s| s.rest_pos.y * s.mass)
            .sum::<f32>()
            / total_mass;
        Self {
            profile,
            config,
            segments,
            bodies,
            muscles,
            targets: [Quat::IDENTITY; BONE_COUNT],
            brain: Brain::new(),
            obstacles: Vec::new(),
            origin,
            total_mass,
            standing_com_height,
            last_balance: None,
            balance_accel: Vec3::ZERO,
            step_foot: None,
        }
    }

    pub fn set_obstacles(&mut self, obstacles: Vec<Obstacle>) {
        self.obstacles = obstacles;
    }
    pub fn state(&self) -> CharacterState {
        self.brain.state
    }
    pub fn balance(&self) -> Option<Balance> {
        self.last_balance
    }
    pub fn bone_pos(&self, bone: Bone) -> Vec3 {
        self.bodies[bone.index()].pos
    }
    pub fn bone_quat(&self, bone: Bone) -> Quat {
        self.bodies[bone.index()].quat
    }
    pub fn com(&self) -> (Vec3, Vec3) {
        let mut p = Vec3::ZERO;
        let mut v = Vec3::ZERO;
        for (i, b) in self.bodies.iter().enumerate() {
            p = p + b.pos * self.segments[i].mass;
            v = v + b.vel * self.segments[i].mass;
        }
        (p * (1.0 / self.total_mass), v * (1.0 / self.total_mass))
    }

    /// Set the animation-pose target for one bone (world space).
    pub fn set_target(&mut self, bone: Bone, target: Quat) {
        self.targets[bone.index()] = target.normalized();
    }

    /// External impulse at a bone (shove, punch, explosion).
    pub fn apply_impulse(&mut self, bone: Bone, impulse: Vec3) {
        let i = bone.index();
        self.bodies[i].vel = self.bodies[i].vel + impulse * self.bodies[i].inv_mass;
        self.brain.on_impulse(impulse.length());
    }

    /// Localised hit: impulse + wound reflex on that limb.
    pub fn apply_hit(&mut self, bone: Bone, impulse: Vec3) {
        self.apply_impulse(bone, impulse);
        self.brain.on_wound(bone);
    }

    pub fn knock_out(&mut self) {
        self.brain.knock_out();
    }
    pub fn wake(&mut self) {
        self.brain.wake();
    }

    /// Motor targets for host-physics (Jolt) mode: run the brain
    /// for `dt` and return per-joint targets/gains. The host
    /// applies them to its own bodies; no standalone integration.
    pub fn motor_targets(&mut self, dt: f32) -> Vec<MotorTarget> {
        let bal = self.evaluate_balance();
        self.last_balance = Some(bal);
        let out = self.brain.update(self.brain_input(dt, bal));
        self.apply_brain_output(out);
        (0..BONE_COUNT)
            .map(|i| MotorTarget {
                bone: self.segments[i].bone,
                target: self.targets[i],
                kp: self.muscles[i].kp * self.muscles[i].activation,
                kd: self.muscles[i].kd,
                max_torque: self.muscles[i].max_torque * self.muscles[i].activation,
            })
            .collect()
    }

    /// Advance the standalone simulation by `dt` seconds.
    pub fn step(&mut self, dt: f32) {
        if dt <= 0.0 {
            return;
        }
        let bal = self.evaluate_balance();
        self.last_balance = Some(bal);
        let out = self.brain.update(self.brain_input(dt, bal));
        self.apply_brain_output(out);

        self.update_balance_controller(bal);
        let sub = self.config.substeps.max(1);
        let h = dt / sub as f32;
        for _ in 0..sub {
            self.substep(h);
        }
    }

    /// Ankle/hip balance strategy + capture-point recovery step:
    /// horizontal corrective acceleration on the trunk toward the
    /// support centre, and a swing-foot spring toward the capture
    /// point while staggering. Capped so big hits still win.
    fn update_balance_controller(&mut self, bal: Balance) {
        self.balance_accel = Vec3::ZERO;
        self.step_foot = None;
        if !matches!(self.brain.state, CharacterState::Standing | CharacterState::Staggering) {
            return;
        }
        let fl = self.bodies[Bone::FootL.index()].pos;
        let fr = self.bodies[Bone::FootR.index()].pos;
        // Reference point is the spawn origin (rest CoM ground
        // projection), not the foot midpoint: feet rest forward
        // of the pelvis, so their midpoint would push the trunk
        // over the toes.
        let err = (self.origin - bal.capture_point).xz();
        // Capture-point correction + gentle root anchor (host
        // locomotion owns the root in a game; standalone mode
        // keeps the character over its spawn point).
        let root_err = (self.origin - bal.com).xz();
        let mut accel = err * 9.0 - bal.com_vel.xz() * 0.8 + root_err * 2.5;
        let cap = 4.5;
        if accel.length() > cap {
            accel = accel.normalized() * cap;
        }
        self.balance_accel = accel;
        if self.brain.state == CharacterState::Staggering {
            let dl = fl.distance_xz(bal.step_target);
            let dr = fr.distance_xz(bal.step_target);
            let foot = if dl < dr { Bone::FootL } else { Bone::FootR };
            self.step_foot = Some((foot, bal.step_target));
        }
    }

    fn brain_input(&self, dt: f32, bal: Balance) -> BrainInput {
        let (com, com_vel) = self.com();
        BrainInput {
            dt,
            balance: bal,
            com,
            com_vel,
            pelvis_pos: self.bodies[Bone::Pelvis.index()].pos,
            head_pos: self.bodies[Bone::Head.index()].pos,
            origin: self.origin,
            height: self.profile.height_m,
        }
    }

    fn apply_brain_output(&mut self, out: crate::brain::BrainOutput) {
        for i in 0..BONE_COUNT {
            self.muscles[i].activation = out.activation[i];
            if let Some(t) = out.target_override[i] {
                self.targets[i] = t;
            }
        }
    }

    fn evaluate_balance(&self) -> Balance {
        let (com, com_vel) = self.com();
        let mut contacts = Vec::new();
        for foot in [Bone::FootL, Bone::FootR] {
            let b = &self.bodies[foot.index()];
            if b.pos.y - self.segments[foot.index()].radius < 0.06 {
                contacts.push(Vec3::new(b.pos.x, 0.0, b.pos.z));
            }
        }
        balance::evaluate(
            com,
            com_vel,
            &contacts,
            self.config.gravity,
            self.profile.height_m * 0.55,
            self.standing_com_height,
        )
    }

    fn substep(&mut self, h: f32) {
        let g = Vec3::new(0.0, -self.config.gravity, 0.0);
        for i in 0..BONE_COUNT {
            let b = &mut self.bodies[i];
            b.prev_pos = b.pos;
            b.prev_quat = b.quat;
            b.vel = b.vel + g * h;
            if matches!(self.segments[i].bone, Bone::Pelvis | Bone::Spine | Bone::Chest) {
                b.vel = b.vel + self.balance_accel * h;
            }
            if let Some((foot, target)) = self.step_foot {
                if self.segments[i].bone == foot {
                    let to = (target - b.pos).xz();
                    let mut a = to * 10.0;
                    if a.length() > 6.0 { a = a.normalized() * 6.0; }
                    b.vel = b.vel + a * h;
                }
            }
            b.vel = b.vel * (1.0 - self.config.linear_damping * h).max(0.0);
            b.ang_vel = b.ang_vel * (1.0 - self.config.angular_damping * h).max(0.0);
            // Muscle torque -> angular acceleration.
            let torque = self.muscles[i].torque(
                b.quat,
                self.targets[i],
                b.ang_vel,
                self.segments[i].inertia,
            );
            b.ang_vel = b.ang_vel + torque * (b.inv_inertia * h);
            b.pos = b.pos + b.vel * h;
            b.quat = b.quat.integrate(b.ang_vel, h);
        }
        for _ in 0..self.config.constraint_iterations.max(1) {
            self.solve_joints();
            self.solve_limits();
            self.solve_contacts();
            if self.config.self_collision {
                self.solve_self_collision();
            }
        }
        for b in &mut self.bodies {
            b.vel = (b.pos - b.prev_pos) * (1.0 / h);
            if b.grounded {
                // Coulomb-ish ground friction on the derived
                // velocity: feet must not skate under muscle and
                // constraint forces.
                let mu = self.config.ground_friction.clamp(0.0, 1.0);
                b.vel.x *= 1.0 - mu * 0.35;
                b.vel.z *= 1.0 - mu * 0.35;
                if b.vel.y < 0.0 { b.vel.y = 0.0; }
            }
            if b.vel.length() > 30.0 { b.vel = b.vel.normalized() * 30.0; }
            b.ang_vel = b.quat.angular_velocity_from(b.prev_quat, h);
            if b.ang_vel.length() > 30.0 { b.ang_vel = b.ang_vel.normalized() * 30.0; }
        }
    }

    /// XPBD ball-socket anchor coincidence with generalised
    /// inverse mass (translation + rotation terms).
    fn solve_joints(&mut self) {
        for i in 0..BONE_COUNT {
            let bone = self.segments[i].bone;
            let Some(parent) = bone.parent() else { continue };
            let p = parent.index();
            let ra = self.bodies[p].quat.rotate(self.segments[i].anchor_on_parent);
            let rb = self.bodies[i].quat.rotate(self.segments[i].anchor_on_self);
            let pa = self.bodies[p].pos + ra;
            let pb = self.bodies[i].pos + rb;
            let c = pb - pa;
            let dist = c.length();
            if dist < 1e-9 {
                continue;
            }
            let n = c * (1.0 / dist);
            let wa = self.bodies[p].inv_mass
                + self.bodies[p].inv_inertia * ra.cross(n).dot(ra.cross(n));
            let wb = self.bodies[i].inv_mass
                + self.bodies[i].inv_inertia * rb.cross(n).dot(rb.cross(n));
            // XPBD: lambda = C / (grad^T W grad), delta = -lambda W grad.
            let lambda = dist / (wa + wb);
            self.bodies[p].pos = self.bodies[p].pos + n * (lambda * self.bodies[p].inv_mass);
            self.bodies[i].pos = self.bodies[i].pos - n * (lambda * self.bodies[i].inv_mass);
            let rot_a = ra.cross(n) * (lambda * self.bodies[p].inv_inertia);
            let rot_b = rb.cross(n) * (-lambda * self.bodies[i].inv_inertia);
            self.bodies[p].quat = Quat::from_axis_angle(rot_a, rot_a.length())
                .mul(self.bodies[p].quat)
                .normalized();
            self.bodies[i].quat = Quat::from_axis_angle(rot_b, rot_b.length())
                .mul(self.bodies[i].quat)
                .normalized();
        }
    }

    /// Hinge / swing-twist cone limits: project the child's
    /// orientation back inside its allowed region relative to
    /// the parent. Rest relative orientation is identity.
    fn solve_limits(&mut self) {
        for i in 0..BONE_COUNT {
            let bone = self.segments[i].bone;
            let Some(parent) = bone.parent() else { continue };
            let pq = self.bodies[parent.index()].quat;
            let rel = pq.conjugate().mul(self.bodies[i].quat);
            let clamped = match self.segments[i].joint {
                JointKind::Hinge { min, max } => {
                    // Flexion about local X; strip other axes.
                    let rv = rel.to_rotation_vector();
                    let flex = rv.x.clamp(min, max);
                    Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), flex)
                }
                JointKind::Cone { swing, twist } => {
                    let rv = rel.to_rotation_vector();
                    // Twist = component about segment axis (Y),
                    // swing = the rest.
                    let twist_c = rv.y.clamp(-twist, twist);
                    let swing_vec = Vec3::new(rv.x, 0.0, rv.z);
                    let swing_len = swing_vec.length();
                    let swing_c = if swing_len > swing && swing_len > 1e-9 {
                        swing_vec * (swing / swing_len)
                    } else {
                        swing_vec
                    };
                    let total = swing_c + Vec3::new(0.0, twist_c, 0.0);
                    let angle = total.length();
                    if angle < 1e-9 {
                        Quat::IDENTITY
                    } else {
                        Quat::from_axis_angle(total, angle)
                    }
                }
            };
            // Limit stiffness follows muscle activation: a limp
            // (unconscious) body collapses instead of standing
            // like a mannequin on its joint limits.
            let stiff = self.muscles[i].activation.clamp(0.05, 1.0);
            let blended = if stiff >= 0.999 {
                clamped
            } else {
                let cur = rel.to_rotation_vector();
                let tgt = clamped.to_rotation_vector();
                let rv = cur + (tgt - cur) * stiff;
                let angle = rv.length();
                if angle < 1e-9 { Quat::IDENTITY } else { Quat::from_axis_angle(rv, angle) }
            };
            self.bodies[i].quat = pq.mul(blended).normalized();
        }
    }

    fn endpoints(&self, i: usize) -> [Vec3; 2] {
        let b = &self.bodies[i];
        let axis = b.quat.rotate(Vec3::Y) * (self.segments[i].length * 0.5);
        [b.pos + axis, b.pos - axis]
    }

    fn solve_contacts(&mut self) {
        for i in 0..BONE_COUNT {
            self.bodies[i].grounded = false;
            let r = self.segments[i].radius;
            for e in self.endpoints(i) {
                // Ground plane y=0.
                if e.y < r {
                    self.bodies[i].grounded = true;
                    let push = r - e.y;
                    self.bodies[i].pos.y += push;
                    // Friction: bleed horizontal motion of the
                    // contact by moving prev_pos toward pos.
                    let mu = self.config.ground_friction.clamp(0.0, 1.0);
                    let dx = self.bodies[i].pos.x - self.bodies[i].prev_pos.x;
                    let dz = self.bodies[i].pos.z - self.bodies[i].prev_pos.z;
                    self.bodies[i].prev_pos.x += dx * mu * 0.5;
                    self.bodies[i].prev_pos.z += dz * mu * 0.5;
                }
                for ob in &self.obstacles {
                    let push = obstacle_push(e, r, *ob);
                    if push.length() > 0.0 {
                        self.bodies[i].pos = self.bodies[i].pos + push;
                    }
                }
            }
        }
    }

    /// Arms/hands vs torso segments only — full self-collision
    /// is unstable and unnecessary; distal-vs-torso is what
    /// stops hands clipping through the chest.
    fn solve_self_collision(&mut self) {
        let torso = [Bone::Pelvis, Bone::Spine, Bone::Chest];
        for bone in [Bone::ForearmL, Bone::HandL, Bone::ForearmR, Bone::HandR] {
            let i = bone.index();
            for t in torso {
                let j = t.index();
                let d = self.bodies[i].pos - self.bodies[j].pos;
                let min_d = self.segments[i].radius + self.segments[j].radius;
                let dist = d.length();
                if dist < min_d && dist > 1e-9 {
                    let push = d * ((min_d - dist) / dist * 0.5);
                    self.bodies[i].pos = self.bodies[i].pos + push;
                    self.bodies[j].pos = self.bodies[j].pos - push;
                }
            }
        }
    }
}

fn obstacle_push(point: Vec3, radius: f32, ob: Obstacle) -> Vec3 {
    match ob {
        Obstacle::Sphere { center, radius: sr } => {
            let d = point - center;
            let min_d = sr + radius;
            let dist = d.length();
            if dist < min_d && dist > 1e-9 {
                d * ((min_d - dist) / dist)
            } else {
                Vec3::ZERO
            }
        }
        Obstacle::Box { min, max } => {
            let clamped = Vec3::new(
                point.x.clamp(min.x, max.x),
                point.y.clamp(min.y, max.y),
                point.z.clamp(min.z, max.z),
            );
            let d = point - clamped;
            let dist = d.length();
            if dist > 1e-9 && dist < radius {
                d * ((radius - dist) / dist)
            } else if dist <= 1e-9 {
                // Inside the box: push out through the top face.
                Vec3::new(0.0, max.y + radius - point.y, 0.0)
            } else {
                Vec3::ZERO
            }
        }
    }
}

