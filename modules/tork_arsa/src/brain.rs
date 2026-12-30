//! Procedural behavioural brain: balance-driven muscle
//! activation, reflexes (brace, head stabilisation, wound
//! reach), stagger/fall/get-up state machine, unconscious limp.
//! Pure decision layer — it reads balance/pose and writes muscle
//! activation + target overrides; the solver does the physics.

use crate::balance::{Balance, BalanceState};
use crate::math::{Quat, Vec3};
use crate::rig::{Bone, BONE_COUNT};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CharacterState {
    Standing,
    Staggering,
    Fallen,
    /// 3-phase get-up: roll/tuck, crouch-lean, rise.
    Recovering,
    Unconscious,
}

#[derive(Clone, Copy, Debug)]
pub struct BrainInput {
    pub dt: f32,
    pub balance: Balance,
    pub com: Vec3,
    pub com_vel: Vec3,
    pub pelvis_pos: Vec3,
    pub head_pos: Vec3,
    pub origin: Vec3,
    pub height: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct BrainOutput {
    pub activation: [f32; BONE_COUNT],
    pub target_override: [Option<Quat>; BONE_COUNT],
}

pub struct Brain {
    pub state: CharacterState,
    state_time: f32,
    wound: Option<(Bone, f32)>, // bone, seconds remaining
    last_impulse: f32,
}

impl Default for Brain {
    fn default() -> Self {
        Self::new()
    }
}

impl Brain {
    pub fn new() -> Self {
        Self {
            state: CharacterState::Standing,
            state_time: 0.0,
            wound: None,
            last_impulse: 0.0,
        }
    }

    pub fn on_impulse(&mut self, magnitude: f32) {
        self.last_impulse = magnitude;
    }
    pub fn on_wound(&mut self, bone: Bone) {
        self.wound = Some((bone, 4.0));
    }
    pub fn knock_out(&mut self) {
        self.state = CharacterState::Unconscious;
        self.state_time = 0.0;
    }
    pub fn wake(&mut self) {
        if self.state == CharacterState::Unconscious {
            self.state = CharacterState::Fallen;
            self.state_time = 0.0;
        }
    }

    pub fn update(&mut self, input: BrainInput) -> BrainOutput {
        self.state_time += input.dt;
        if let Some((_, t)) = &mut self.wound {
            *t -= input.dt;
            if *t <= 0.0 {
                self.wound = None;
            }
        }
        self.transition(&input);

        let mut out = BrainOutput {
            activation: [1.0; BONE_COUNT],
            target_override: [None; BONE_COUNT],
        };
        match self.state {
            CharacterState::Unconscious => {
                out.activation = [0.0; BONE_COUNT];
            }
            CharacterState::Fallen => {
                // Fight weakly while down (writhe), save strength
                // for the get-up; head still tries to level.
                out.activation = [0.25; BONE_COUNT];
                out.activation[Bone::Head.index()] = 0.6;
                out.activation[Bone::Neck.index()] = 0.6;
            }
            CharacterState::Recovering => {
                // Phase ramp: crouch (0-0.5s) weak legs, rise
                // (0.5-1.4s) full leg/trunk drive to rest pose.
                let phase = (self.state_time / 1.4).clamp(0.0, 1.0);
                for i in 0..BONE_COUNT {
                    out.activation[i] = 0.4 + 0.6 * phase;
                    out.target_override[i] = Some(Quat::IDENTITY);
                }
            }
            CharacterState::Standing | CharacterState::Staggering => {
                // Stagger: drive trunk/legs harder, arms windmill
                // (brace targets forward) to catch balance.
                if self.state == CharacterState::Staggering {
                    for bone in [Bone::Pelvis, Bone::Spine, Bone::Chest] {
                        out.activation[bone.index()] = 1.0;
                    }
                    let brace = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), -1.1);
                    out.target_override[Bone::UpperArmL.index()] = Some(brace);
                    out.target_override[Bone::UpperArmR.index()] = Some(brace);
                }
                // Vestibular head stabilisation: head target is
                // always level, whatever the trunk is doing.
                out.target_override[Bone::Head.index()] = Some(Quat::IDENTITY);
                out.target_override[Bone::Neck.index()] = Some(Quat::IDENTITY);
            }
        }

        // Brace for impact: falling fast toward the ground.
        if input.com_vel.y < -2.5 && input.com.y < input.height * 0.8 {
            let brace = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), -1.4);
            out.target_override[Bone::UpperArmL.index()] = Some(brace);
            out.target_override[Bone::UpperArmR.index()] = Some(brace);
            out.activation[Bone::UpperArmL.index()] = 1.0;
            out.activation[Bone::UpperArmR.index()] = 1.0;
        }

        // Wound reflex: wounded limb weakens; the opposite hand
        // reaches across toward it, trunk hunches toward pain.
        if let Some((bone, _)) = self.wound {
            out.activation[bone.index()] *= 0.3;
            let reach = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), 0.9);
            let other = match bone {
                Bone::UpperArmL | Bone::ForearmL | Bone::HandL => Some(Bone::UpperArmR),
                Bone::UpperArmR | Bone::ForearmR | Bone::HandR => Some(Bone::UpperArmL),
                _ => None,
            };
            if let Some(o) = other {
                out.target_override[o.index()] = Some(reach);
            }
            let hunch = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), 0.35);
            out.target_override[Bone::Spine.index()] = Some(hunch);
        }
        out
    }

    fn transition(&mut self, input: &BrainInput) {
        use CharacterState::*;
        let bal = input.balance.state;
        let next = match self.state {
            Unconscious => Unconscious, // only wake() leaves this
            Standing => match bal {
                BalanceState::Balanced | BalanceState::Airborne => Standing,
                BalanceState::Staggering => Staggering,
                BalanceState::Fallen => Fallen,
            },
            Staggering => match bal {
                BalanceState::Balanced => Standing,
                BalanceState::Fallen => Fallen,
                _ => Staggering,
            },
            Fallen => {
                // Realistic floor delay before attempting get-up;
                // a fresh big impulse resets the wait.
                if self.last_impulse > 250.0 {
                    self.last_impulse = 0.0;
                    Fallen
                } else if self.state_time > 1.2 {
                    Recovering
                } else {
                    Fallen
                }
            }
            Recovering => {
                if bal == BalanceState::Fallen && self.state_time > 0.4 {
                    Fallen // interrupted mid-rise
                } else if self.state_time > 1.4
                    && matches!(bal, BalanceState::Balanced | BalanceState::Staggering)
                {
                    Standing
                } else if self.state_time > 3.0 {
                    Fallen // could not get up; retry after delay
                } else {
                    Recovering
                }
            }
        };
        if next != self.state {
            self.state = next;
            self.state_time = 0.0;
        }
        self.last_impulse *= 0.9;
    }
}
