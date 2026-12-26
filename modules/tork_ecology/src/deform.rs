//! Muscle / tendon deformation parameters + dual-quaternion skinning
//! CPU reference.
//!
//! Linear-blend skinning collapses volume at twisted joints (the
//! classic "candy wrapper" elbow). Dual-quaternion linear blending
//! (DLB) keeps the transform rigid, which is what RDR2-class
//! characters need before muscle bulge and wrinkle detail are layered
//! on top. This module is the CPU reference the GPU skinning shader
//! must match: same blend, same sign-flip rule, same normalisation.
//!
//! On top of the rigid base:
//! - [`Muscle`]: activation redistributes skin weights toward the
//!   muscle's joint and reports a bulge factor for corrective shapes.
//! - [`tendon_tension`]: a stiff spring model for tendon stretch.
//! - [`wrinkle_factor`]: compression-side wrinkle amount from joint
//!   bend, feeding normal-map / displacement blending.

use crate::clamp_f32;

/// Quaternion, `w` first. Not guaranteed normalised unless built via
/// [`Quat::from_axis_angle`] / [`Quat::normalized`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quat {
    pub w: f32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Quat {
    pub const IDENTITY: Quat = Quat {
        w: 1.0,
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };

    pub fn from_axis_angle(axis: [f32; 3], angle_rad: f32) -> Quat {
        let len = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
        if len < 1e-8 || !angle_rad.is_finite() {
            return Quat::IDENTITY;
        }
        let half = angle_rad * 0.5;
        let s = half.sin() / len;
        Quat {
            w: half.cos(),
            x: axis[0] * s,
            y: axis[1] * s,
            z: axis[2] * s,
        }
    }

    pub fn mul(self, o: Quat) -> Quat {
        Quat {
            w: self.w * o.w - self.x * o.x - self.y * o.y - self.z * o.z,
            x: self.w * o.x + self.x * o.w + self.y * o.z - self.z * o.y,
            y: self.w * o.y - self.x * o.z + self.y * o.w + self.z * o.x,
            z: self.w * o.z + self.x * o.y - self.y * o.x + self.z * o.w,
        }
    }

    pub fn conjugate(self) -> Quat {
        Quat {
            w: self.w,
            x: -self.x,
            y: -self.y,
            z: -self.z,
        }
    }

    pub fn dot(self, o: Quat) -> f32 {
        self.w * o.w + self.x * o.x + self.y * o.y + self.z * o.z
    }

    pub fn normalized(self) -> Quat {
        let len = self.dot(self).sqrt();
        if len < 1e-8 {
            Quat::IDENTITY
        } else {
            let inv = 1.0 / len;
            Quat {
                w: self.w * inv,
                x: self.x * inv,
                y: self.y * inv,
                z: self.z * inv,
            }
        }
    }

    pub fn scale(self, s: f32) -> Quat {
        Quat {
            w: self.w * s,
            x: self.x * s,
            y: self.y * s,
            z: self.z * s,
        }
    }

    pub fn add(self, o: Quat) -> Quat {
        Quat {
            w: self.w + o.w,
            x: self.x + o.x,
            y: self.y + o.y,
            z: self.z + o.z,
        }
    }

    /// Rotate a vector (assumes a unit quaternion).
    pub fn rotate(self, v: [f32; 3]) -> [f32; 3] {
        let qv = Quat {
            w: 0.0,
            x: v[0],
            y: v[1],
            z: v[2],
        };
        let r = self.mul(qv).mul(self.conjugate());
        [r.x, r.y, r.z]
    }
}

/// Rigid transform as a dual quaternion: `real` is the rotation,
/// `dual = 0.5 · t̂ · real` encodes translation `t`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DualQuat {
    pub real: Quat,
    pub dual: Quat,
}

impl DualQuat {
    pub const IDENTITY: DualQuat = DualQuat {
        real: Quat::IDENTITY,
        dual: Quat {
            w: 0.0,
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
    };

    pub fn from_rotation_translation(rotation: Quat, translation: [f32; 3]) -> DualQuat {
        let real = rotation.normalized();
        let t = Quat {
            w: 0.0,
            x: translation[0],
            y: translation[1],
            z: translation[2],
        };
        DualQuat {
            real,
            dual: t.mul(real).scale(0.5),
        }
    }

    pub fn translation(self) -> [f32; 3] {
        // t = 2 · (dual · conj(real)) vector part.
        let t = self.dual.mul(self.real.conjugate()).scale(2.0);
        [t.x, t.y, t.z]
    }

    /// Project back onto the unit dual-quaternion manifold (what a
    /// blended result needs before use).
    pub fn normalized(self) -> DualQuat {
        let len = self.real.dot(self.real).sqrt();
        if len < 1e-8 {
            return DualQuat::IDENTITY;
        }
        let real = self.real.scale(1.0 / len);
        // Orthogonalise dual against real, then scale by 1/len.
        let d = real.dot(self.dual);
        let dual = Quat {
            w: (self.dual.w - real.w * d) / len,
            x: (self.dual.x - real.x * d) / len,
            y: (self.dual.y - real.y * d) / len,
            z: (self.dual.z - real.z * d) / len,
        };
        DualQuat { real, dual }
    }

    pub fn transform_point(self, p: [f32; 3]) -> [f32; 3] {
        let r = self.real.rotate(p);
        let t = self.translation();
        [r[0] + t[0], r[1] + t[1], r[2] + t[2]]
    }

    fn add_scaled(self, o: DualQuat, s: f32) -> DualQuat {
        DualQuat {
            real: self.real.add(o.real.scale(s)),
            dual: self.dual.add(o.dual.scale(s)),
        }
    }
}

/// One joint influence on a vertex.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SkinInfluence {
    pub joint: u32,
    pub weight: f32,
}

/// Normalise influence weights to sum to 1 (zero-sum input becomes
/// a single full-weight influence on the first joint, or identity
/// joint 0 when empty).
pub fn normalize_weights(influences: &mut Vec<SkinInfluence>) {
    influences.retain(|i| i.weight > 0.0 && i.weight.is_finite());
    let sum: f32 = influences.iter().map(|i| i.weight).sum();
    if sum < 1e-8 {
        let joint = influences.first().map(|i| i.joint).unwrap_or(0);
        influences.clear();
        influences.push(SkinInfluence {
            joint,
            weight: 1.0,
        });
        return;
    }
    for i in influences.iter_mut() {
        i.weight /= sum;
    }
}

/// Blend joint dual quaternions by weight (DLB). Influences whose
/// rotation points into the opposite hemisphere from the first are
/// sign-flipped first — skipping that is the classic DLB bug that
/// makes limbs spin the long way around.
pub fn blend_dual_quats(influences: &[SkinInfluence], joints: &[DualQuat]) -> DualQuat {
    let mut acc = DualQuat {
        real: Quat {
            w: 0.0,
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        dual: Quat {
            w: 0.0,
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
    };
    let mut reference: Option<Quat> = None;
    let mut total = 0.0f32;
    for inf in influences {
        if inf.weight <= 0.0 || !inf.weight.is_finite() {
            continue;
        }
        let dq = joints
            .get(inf.joint as usize)
            .copied()
            .unwrap_or(DualQuat::IDENTITY);
        let sign = match reference {
            None => {
                reference = Some(dq.real);
                1.0
            }
            Some(r) => {
                if r.dot(dq.real) < 0.0 {
                    -1.0
                } else {
                    1.0
                }
            }
        };
        acc = acc.add_scaled(dq, inf.weight * sign);
        total += inf.weight;
    }
    if total < 1e-8 {
        return DualQuat::IDENTITY;
    }
    acc.normalized()
}

/// CPU reference skinning of one vertex.
pub fn skin_vertex_dlb(
    position: [f32; 3],
    influences: &[SkinInfluence],
    joints: &[DualQuat],
) -> [f32; 3] {
    blend_dual_quats(influences, joints).transform_point(position)
}

/// A muscle driving corrective deformation on one joint.
#[derive(Debug, Clone)]
pub struct Muscle {
    pub name: String,
    pub joint: u32,
    /// 0 = relaxed, 1 = fully contracted.
    pub activation: f32,
    /// Maximum extra radius at full contraction (fraction, e.g. 0.18).
    pub max_bulge: f32,
    /// How strongly activation pulls skin weights toward this joint.
    pub weight_pull: f32,
}

impl Muscle {
    pub fn new(name: &str, joint: u32, max_bulge: f32) -> Muscle {
        Muscle {
            name: name.to_string(),
            joint,
            activation: 0.0,
            max_bulge: clamp_f32(max_bulge, 0.0, 1.0),
            weight_pull: 0.35,
        }
    }

    pub fn set_activation(&mut self, activation: f32) {
        self.activation = clamp_f32(activation, 0.0, 1.0);
    }

    /// Bulge factor for corrective blend shapes: eased (muscles swell
    /// late in the contraction), `1.0 + max_bulge · activation²`.
    pub fn bulge_factor(&self) -> f32 {
        1.0 + self.max_bulge * self.activation * self.activation
    }

    /// Slide a vertex outward along its normal by the bulge amount,
    /// scaled by how much this muscle's joint owns the vertex.
    pub fn apply_bulge(
        &self,
        position: [f32; 3],
        normal: [f32; 3],
        joint_weight: f32,
        radius: f32,
    ) -> [f32; 3] {
        let amount = (self.bulge_factor() - 1.0)
            * clamp_f32(joint_weight, 0.0, 1.0)
            * radius.max(0.0);
        [
            position[0] + normal[0] * amount,
            position[1] + normal[1] * amount,
            position[2] + normal[2] * amount,
        ]
    }

    /// Redistribute skin weights toward this muscle's joint in
    /// proportion to activation, then renormalise. Vertices not
    /// influenced by the joint gain a small influence (capped list
    /// growth: callers prune to their top-N afterwards).
    pub fn adjust_weights(&self, influences: &mut Vec<SkinInfluence>) {
        if self.activation <= 0.0 {
            return;
        }
        let pull = clamp_f32(self.weight_pull, 0.0, 1.0) * self.activation;
        let mut found = false;
        for inf in influences.iter_mut() {
            if inf.joint == self.joint {
                inf.weight += pull * (1.0 - inf.weight);
                found = true;
            } else {
                inf.weight *= 1.0 - pull * 0.5;
            }
        }
        if !found {
            influences.push(SkinInfluence {
                joint: self.joint,
                weight: pull * 0.5,
            });
        }
        normalize_weights(influences);
    }
}

/// Tendon tension from activation and stretch. Tendons are stiff:
/// tension rises sharply once stretch passes the slack region.
/// Returns a normalised 0..~2 force factor for jiggle/secondary
/// motion drivers (not Newtons — scale at the call site).
pub fn tendon_tension(activation: f32, stretch: f32, stiffness: f32) -> f32 {
    let a = clamp_f32(activation, 0.0, 1.0);
    let s = clamp_f32(stretch, -0.5, 1.0);
    let k = clamp_f32(stiffness, 0.0, 100.0);
    // Slack below 0 stretch contributes almost nothing.
    let elastic = if s > 0.0 { k * s * s } else { k * 0.05 * s };
    clamp_f32(a * 0.6 + elastic, 0.0, 2.0)
}

/// Wrinkle amount on the compression side of a bending joint:
/// 0 at/under the rest angle, rising smoothly to 1 at `full_bend`.
/// Feed into wrinkle normal-map blend and displacement.
pub fn wrinkle_factor(joint_angle_rad: f32, rest_angle_rad: f32, full_bend_rad: f32) -> f32 {
    if !joint_angle_rad.is_finite() || full_bend_rad <= rest_angle_rad {
        return 0.0;
    }
    let t = clamp_f32(
        (joint_angle_rad - rest_angle_rad) / (full_bend_rad - rest_angle_rad),
        0.0,
        1.0,
    );
    // Smoothstep so wrinkles fade in without a visible pop.
    t * t * (3.0 - 2.0 * t)
}

/// Wrinkle displacement along the normal at surface coordinate `u`:
/// a sine fold pattern whose depth scales with the wrinkle factor.
pub fn wrinkle_displacement(factor: f32, u: f32, frequency: f32, depth: f32) -> f32 {
    clamp_f32(factor, 0.0, 1.0) * depth.max(0.0) * (u * frequency.max(0.0)).sin()
}
