//! Weapon mounting solver: rest the weapon on cover for stability.
//!
//! The game supplies geometry through the [`CoverRaycast`]
//! abstraction (its physics scene, a navmesh, test boxes — this
//! crate does not care). The solver probes for a ledge in front of
//! the soldier: a near-horizontal surface at a usable height below
//! the eye, with clear line of fire over it for the weapon's
//! length. Candidates are scored by how close the ledge height is
//! to ideal and how flat it is; side probes measure the yaw arc
//! the soldier can sweep while staying mounted.
//!
//! A concrete [`AabbCover`] raycaster over axis-aligned boxes is
//! included for tests, grey-box levels and simple cover props.

use crate::vec3::Vec3;

/// One raycast result.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RayHit {
    pub point: Vec3,
    pub normal: Vec3,
    pub distance: f32,
}

/// Geometry query the mounting solver needs. Implement over the
/// engine's physics scene; `dir` is normalised by the caller.
pub trait CoverRaycast {
    fn raycast(&self, origin: Vec3, dir: Vec3, max_dist: f32) -> Option<RayHit>;
}

/// Axis-aligned box cover set with slab-method raycasts.
#[derive(Clone, Debug, Default)]
pub struct AabbCover {
    /// `(min, max)` corners per box.
    pub boxes: Vec<(Vec3, Vec3)>,
}

impl AabbCover {
    pub fn new(boxes: Vec<(Vec3, Vec3)>) -> Self {
        Self { boxes }
    }

    /// A wall/ledge box from centre + full size.
    pub fn add_box(&mut self, center: Vec3, size: Vec3) {
        let half = size * 0.5;
        self.boxes.push((center - half, center + half));
    }
}

impl CoverRaycast for AabbCover {
    fn raycast(&self, origin: Vec3, dir: Vec3, max_dist: f32) -> Option<RayHit> {
        let mut best: Option<RayHit> = None;
        for (min, max) in &self.boxes {
            let mins = [min.x, min.y, min.z];
            let maxs = [max.x, max.y, max.z];
            let o = [origin.x, origin.y, origin.z];
            let d = [dir.x, dir.y, dir.z];
            let mut t_near = 0.0f32;
            let mut t_far = max_dist;
            let mut near_axis = usize::MAX;
            let mut ok = true;
            for axis in 0..3 {
                if d[axis].abs() <= f32::EPSILON {
                    if o[axis] < mins[axis] || o[axis] > maxs[axis] {
                        ok = false;
                        break;
                    }
                } else {
                    let inv = 1.0 / d[axis];
                    let mut t0 = (mins[axis] - o[axis]) * inv;
                    let mut t1 = (maxs[axis] - o[axis]) * inv;
                    if t0 > t1 {
                        std::mem::swap(&mut t0, &mut t1);
                    }
                    if t0 > t_near {
                        t_near = t0;
                        near_axis = axis;
                    }
                    t_far = t_far.min(t1);
                    if t_near > t_far {
                        ok = false;
                        break;
                    }
                }
            }
            if !ok || near_axis == usize::MAX || t_near <= 0.0 || t_near > max_dist {
                continue;
            }
            if best.map(|b| t_near < b.distance).unwrap_or(true) {
                let mut n = [0.0f32; 3];
                n[near_axis] = if d[near_axis] > 0.0 { -1.0 } else { 1.0 };
                best = Some(RayHit {
                    point: origin + dir * t_near,
                    normal: Vec3::new(n[0], n[1], n[2]),
                    distance: t_near,
                });
            }
        }
        best
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MountRequest {
    /// Soldier eye position.
    pub eye: Vec3,
    /// Aim direction (normalised by the solver).
    pub aim_dir: Vec3,
    /// Weapon length from shoulder to muzzle, metres.
    pub weapon_length: f32,
}

impl MountRequest {
    pub fn new(eye: Vec3, aim_dir: Vec3) -> Self {
        Self {
            eye,
            aim_dir,
            weapon_length: 0.85,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MountKind {
    /// Weapon rested on a ledge/wall top.
    Rested,
    /// Low ledge: bipod-style mount, steadier but slower to leave.
    Bipod,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MountSolution {
    pub kind: MountKind,
    /// Point on the cover surface where the weapon rests.
    pub mount_point: Vec3,
    pub surface_normal: Vec3,
    /// 0..1 — how good the rest is.
    pub stability: f32,
    /// Recoil multiplier while mounted (lower is better).
    pub recoil_factor: f32,
    /// Total yaw sweep available while mounted, degrees.
    pub yaw_arc_deg: f32,
}

/// Solve for a weapon mount in front of the soldier. Returns
/// `None` when there is no usable ledge (open ground, wall in the
/// face, ledge too high/low, line of fire blocked).
///
/// Deterministic: fixed probe distances in fixed order, best
/// score wins, ties keep the nearer probe.
pub fn solve_mount(caster: &dyn CoverRaycast, req: &MountRequest) -> Option<MountSolution> {
    let aim = req.aim_dir.normalized();
    if aim.length() <= f32::EPSILON {
        return None;
    }
    // Horizontal aim for ledge probing (mounting is about the
    // surface in front, not where the muzzle points vertically).
    let flat = Vec3::new(aim.x, 0.0, aim.z);
    if flat.length() <= f32::EPSILON {
        return None;
    }
    let flat = flat.normalized();

    // A wall right in the face leaves no room for the weapon.
    if let Some(hit) = caster.raycast(req.eye, aim, req.weapon_length * 0.6) {
        if hit.normal.y.abs() < 0.7 {
            return None;
        }
    }

    let mut best: Option<MountSolution> = None;
    for probe_dist in [0.45f32, 0.65, 0.85] {
        let probe_top = req.eye + flat * probe_dist + Vec3::UP * 0.4;
        let Some(hit) = caster.raycast(probe_top, Vec3::new(0.0, -1.0, 0.0), 2.2) else {
            continue;
        };
        // Ledge must be a top surface at a usable drop below eye.
        if hit.normal.y < 0.7 {
            continue;
        }
        let drop = req.eye.y - hit.point.y;
        if !(0.15..=1.35).contains(&drop) {
            continue;
        }
        // Line of fire over the ledge must clear the weapon.
        let muzzle = hit.point + Vec3::UP * 0.12;
        if caster
            .raycast(muzzle, aim, req.weapon_length + 0.4)
            .is_some()
        {
            continue;
        }
        // Score: ideal drop ~0.55 m (chest-height rest), flatness.
        let height_score = 1.0 - ((drop - 0.55).abs() / 0.8).clamp(0.0, 1.0);
        let stability = (0.35 + 0.45 * height_score + 0.20 * hit.normal.y).clamp(0.0, 1.0);

        // Yaw arc: side probes at ±15°/±30° from the mount point.
        let mut clear_probes = 0;
        for deg in [-30.0f32, -15.0, 15.0, 30.0] {
            let dir = aim.rotated_yaw(deg.to_radians());
            if caster.raycast(muzzle, dir, req.weapon_length).is_none() {
                clear_probes += 1;
            }
        }
        let solution = MountSolution {
            kind: if drop > 0.95 {
                MountKind::Bipod
            } else {
                MountKind::Rested
            },
            mount_point: hit.point,
            surface_normal: hit.normal,
            stability,
            recoil_factor: 1.0 - 0.65 * stability,
            yaw_arc_deg: 40.0 + 10.0 * clear_probes as f32,
        };
        if best.map(|b| stability > b.stability).unwrap_or(true) {
            best = Some(solution);
        }
    }
    if best.is_some() {
        return best;
    }

    // Fallback: wall-edge mount. No ledge, but a vertical surface
    // beside the aim line (wall corner, door frame, vehicle hull)
    // still steadies the weapon while the barrel clears the edge
    // — less stable than a ledge rest, narrower yaw arc. Diagonal
    // chest-height probes find the surface; the eye ray must be
    // clear, which is what makes it an edge and not a face-plant.
    if caster
        .raycast(req.eye, aim, req.weapon_length + 0.4)
        .is_none()
    {
        let probe = req.eye - Vec3::UP * 0.35;
        for deg in [-25.0f32, 25.0] {
            let dir = flat.rotated_yaw(deg.to_radians());
            if let Some(hit) = caster.raycast(probe, dir, 1.0) {
                let facing = hit.normal.dot(dir) < -0.5 && hit.normal.y.abs() < 0.4;
                if facing && hit.distance >= 0.4 {
                    let stability = 0.55;
                    return Some(MountSolution {
                        kind: MountKind::Rested,
                        mount_point: hit.point,
                        surface_normal: hit.normal,
                        stability,
                        recoil_factor: 1.0 - 0.65 * stability,
                        yaw_arc_deg: 35.0,
                    });
                }
            }
        }
    }
    None
}
