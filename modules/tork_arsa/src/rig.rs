//! Anthropometric 17-bone humanoid rig + procedural BodyProfile
//! scaling. Segment mass fractions follow published biomechanics
//! tables (de Leva 1996 adjustments of Zatsiorsky data); lengths
//! are height fractions. Own implementation.

use crate::math::Vec3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum Bone {
    Pelvis = 0,
    Spine,
    Chest,
    Neck,
    Head,
    UpperArmL,
    ForearmL,
    HandL,
    UpperArmR,
    ForearmR,
    HandR,
    ThighL,
    ShinL,
    FootL,
    ThighR,
    ShinR,
    FootR,
}

pub const BONE_COUNT: usize = 17;

impl Bone {
    pub fn index(self) -> usize {
        self as usize
    }
    pub fn parent(self) -> Option<Bone> {
        use Bone::*;
        Some(match self {
            Pelvis => return None,
            Spine => Pelvis,
            Chest => Spine,
            Neck => Chest,
            Head => Neck,
            UpperArmL => Chest,
            ForearmL => UpperArmL,
            HandL => ForearmL,
            UpperArmR => Chest,
            ForearmR => UpperArmR,
            HandR => ForearmR,
            ThighL => Pelvis,
            ShinL => ThighL,
            FootL => ShinL,
            ThighR => Pelvis,
            ShinR => ThighR,
            FootR => ShinR,
        })
    }
    pub fn is_distal(self) -> bool {
        matches!(self, Bone::HandL | Bone::HandR | Bone::ForearmL | Bone::ForearmR)
    }
    pub fn is_leg(self) -> bool {
        matches!(
            self,
            Bone::ThighL | Bone::ShinL | Bone::FootL | Bone::ThighR | Bone::ShinR | Bone::FootR
        )
    }
}

/// Joint limit model between a bone and its parent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum JointKind {
    /// 1-DOF hinge (knee, elbow): flexion about local X only,
    /// `min..=max` radians, never bends backward past `min`.
    Hinge { min: f32, max: f32 },
    /// Elliptical swing-twist cone (shoulder, hip, spine, neck,
    /// wrist, ankle): swing angle and twist angle each capped.
    Cone { swing: f32, twist: f32 },
}

#[derive(Clone, Copy, Debug)]
pub struct Segment {
    pub bone: Bone,
    /// Rest-pose centre, character-local (origin at ground under
    /// pelvis, Y up, facing +Z), metres.
    pub rest_pos: Vec3,
    /// Segment length along its local Y axis, metres.
    pub length: f32,
    /// Capsule radius, metres.
    pub radius: f32,
    pub mass: f32,
    /// Scalar inertia approximation about the centre (kg·m²),
    /// solid-cylinder transverse term.
    pub inertia: f32,
    pub joint: JointKind,
    /// Anchor on the parent segment (parent-local), where this
    /// bone attaches. Zero for the root.
    pub anchor_on_parent: Vec3,
    /// Anchor on this segment (local), the proximal end.
    pub anchor_on_self: Vec3,
}

/// Procedural body scaling: any height/mass/muscle build, applied
/// when the rig is (re)built. Ranges are clamped to sane human
/// limits so a bad profile cannot produce a degenerate rig.
#[derive(Clone, Copy, Debug)]
pub struct BodyProfile {
    pub height_m: f32,
    pub mass_kg: f32,
    /// Muscle ratio: scales limb radius and muscle torque gains.
    pub muscle: f32,
}

impl Default for BodyProfile {
    fn default() -> Self {
        Self { height_m: 1.75, mass_kg: 75.0, muscle: 1.0 }
    }
}

impl BodyProfile {
    pub fn clamped(self) -> Self {
        Self {
            height_m: self.height_m.clamp(1.40, 2.40),
            mass_kg: self.mass_kg.clamp(40.0, 180.0),
            muscle: self.muscle.clamp(0.25, 2.0),
        }
    }
}

// (bone, centre height frac, centre x frac, centre z frac,
//  length frac, radius frac, mass fraction, joint)
struct Row {
    bone: Bone,
    y: f32,
    x: f32,
    z: f32,
    len: f32,
    rad: f32,
    mass_frac: f32,
    joint: JointKind,
}

const fn cone(swing_deg: f32, twist_deg: f32) -> JointKind {
    JointKind::Cone {
        swing: swing_deg * std::f32::consts::PI / 180.0,
        twist: twist_deg * std::f32::consts::PI / 180.0,
    }
}
const fn hinge(min_deg: f32, max_deg: f32) -> JointKind {
    JointKind::Hinge {
        min: min_deg * std::f32::consts::PI / 180.0,
        max: max_deg * std::f32::consts::PI / 180.0,
    }
}

fn rows() -> [Row; BONE_COUNT] {
    use Bone::*;
    // Arms hang down in rest pose; segment axis is local Y, so a
    // hanging arm segment still has identity rest orientation and
    // its centre is below its proximal anchor.
    [
        Row { bone: Pelvis, y: 0.545, x: 0.0, z: 0.0, len: 0.11, rad: 0.085, mass_frac: 0.142, joint: cone(35.0, 25.0) },
        Row { bone: Spine, y: 0.655, x: 0.0, z: 0.0, len: 0.11, rad: 0.080, mass_frac: 0.120, joint: cone(30.0, 25.0) },
        Row { bone: Chest, y: 0.765, x: 0.0, z: 0.0, len: 0.11, rad: 0.090, mass_frac: 0.200, joint: cone(30.0, 30.0) },
        Row { bone: Neck, y: 0.845, x: 0.0, z: 0.0, len: 0.05, rad: 0.035, mass_frac: 0.020, joint: cone(40.0, 45.0) },
        Row { bone: Head, y: 0.915, x: 0.0, z: 0.0, len: 0.13, rad: 0.065, mass_frac: 0.069, joint: cone(45.0, 60.0) },
        Row { bone: UpperArmL, y: 0.700, x: 0.125, z: 0.0, len: 0.19, rad: 0.038, mass_frac: 0.027, joint: cone(170.0, 90.0) },
        Row { bone: ForearmL, y: 0.530, x: 0.125, z: 0.0, len: 0.16, rad: 0.030, mass_frac: 0.016, joint: hinge(-145.0, 5.0) },
        Row { bone: HandL, y: 0.425, x: 0.125, z: 0.0, len: 0.09, rad: 0.024, mass_frac: 0.006, joint: cone(70.0, 45.0) },
        Row { bone: UpperArmR, y: 0.700, x: -0.125, z: 0.0, len: 0.19, rad: 0.038, mass_frac: 0.027, joint: cone(170.0, 90.0) },
        Row { bone: ForearmR, y: 0.530, x: -0.125, z: 0.0, len: 0.16, rad: 0.030, mass_frac: 0.016, joint: hinge(-145.0, 5.0) },
        Row { bone: HandR, y: 0.425, x: -0.125, z: 0.0, len: 0.09, rad: 0.024, mass_frac: 0.006, joint: cone(70.0, 45.0) },
        Row { bone: ThighL, y: 0.410, x: 0.058, z: 0.0, len: 0.245, rad: 0.055, mass_frac: 0.141, joint: cone(120.0, 45.0) },
        Row { bone: ShinL, y: 0.175, x: 0.058, z: 0.0, len: 0.235, rad: 0.040, mass_frac: 0.043, joint: hinge(-5.0, 140.0) },
        Row { bone: FootL, y: 0.055, x: 0.058, z: 0.0, len: 0.07, rad: 0.020, mass_frac: 0.014, joint: hinge(-35.0, 45.0) },
        Row { bone: ThighR, y: 0.410, x: -0.058, z: 0.0, len: 0.245, rad: 0.055, mass_frac: 0.141, joint: cone(120.0, 45.0) },
        Row { bone: ShinR, y: 0.175, x: -0.058, z: 0.0, len: 0.235, rad: 0.040, mass_frac: 0.043, joint: hinge(-5.0, 140.0) },
        Row { bone: FootR, y: 0.055, x: -0.058, z: 0.0, len: 0.07, rad: 0.020, mass_frac: 0.014, joint: hinge(-35.0, 45.0) },
    ]
}

/// Build the 17 segments for a profile. Mass fractions are
/// normalised so segment masses sum exactly to profile mass;
/// limb radius scales with muscle ratio and mass/height bulk.
pub fn build_rig(profile: BodyProfile) -> [Segment; BONE_COUNT] {
    let p = profile.clamped();
    let rows = rows();
    let frac_sum: f32 = rows.iter().map(|r| r.mass_frac).sum();
    // Bulk: cross-section grows with mass per height, muscle
    // ratio fattens limbs more than torso.
    let bulk = ((p.mass_kg / 75.0) * (1.75 / p.height_m)).sqrt().clamp(0.6, 1.9);
    let mut segs: [Segment; BONE_COUNT] = std::array::from_fn(|_| Segment {
        bone: Bone::Pelvis,
        rest_pos: Vec3::ZERO,
        length: 0.0,
        radius: 0.0,
        mass: 0.0,
        inertia: 0.0,
        joint: cone(0.0, 0.0),
        anchor_on_parent: Vec3::ZERO,
        anchor_on_self: Vec3::ZERO,
    });
    for row in &rows {
        let limb = row.bone.is_leg() || row.bone.is_distal()
            || matches!(row.bone, Bone::UpperArmL | Bone::UpperArmR);
        let rad_scale = bulk * if limb { 0.75 + 0.25 * p.muscle } else { 1.0 };
        let length = row.len * p.height_m;
        let radius = row.rad * p.height_m * rad_scale;
        let mass = p.mass_kg * row.mass_frac / frac_sum;
        // Solid cylinder transverse inertia about centre.
        let inertia = mass * (3.0 * radius * radius + length * length) / 12.0;
        segs[row.bone.index()] = Segment {
            bone: row.bone,
            rest_pos: Vec3::new(row.x * p.height_m, row.y * p.height_m, row.z * p.height_m),
            length,
            radius,
            mass,
            inertia: inertia.max(1e-5),
            joint: row.joint,
            anchor_on_parent: Vec3::ZERO,
            anchor_on_self: Vec3::ZERO,
        };
    }
    // Anchors: proximal end of the child; on the parent, the same
    // world point expressed in parent-local rest coordinates
    // (rest orientations are identity, so local == world offset).
    for i in 0..BONE_COUNT {
        let bone = segs[i].bone;
        if let Some(parent) = bone.parent() {
            // Proximal end: limbs attach at their top (+Y half;
            // hanging arms and standing legs alike), the torso
            // chain and head attach at their bottom (-Y half).
            let sign = if matches!(bone, Bone::Spine | Bone::Chest | Bone::Neck | Bone::Head) {
                -1.0
            } else {
                1.0
            };
            let proximal = Vec3::new(0.0, sign * segs[i].length * 0.5, 0.0);
            let joint_world = segs[i].rest_pos + proximal;
            segs[i].anchor_on_self = proximal;
            segs[i].anchor_on_parent = joint_world - segs[parent.index()].rest_pos;
        }
    }
    segs
}
