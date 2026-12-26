//! Two-bone IK in the leg plane (law of cosines): given hip and
//! foot positions and upper/lower lengths, produce knee position
//! and joint angles. `bend_sign` chooses knee forward/backward
//! (front legs of most quadrupeds bend backward, rear forward —
//! caller decides per leg).

#[derive(Clone, Copy, Debug)]
pub struct IkSolution {
    pub knee: [f32; 3],
    /// Angle at the hip between body-forward and upper leg, rad.
    pub hip_angle_rad: f32,
    /// Interior knee angle, rad (pi = straight).
    pub knee_angle_rad: f32,
    /// True when the target was beyond reach and got clamped.
    pub clamped: bool,
}

/// Solve in 3D: the knee lies in the plane spanned by the
/// hip->foot direction and `pole_direction` (where the knee
/// points). All positions world-space [x, y, z].
pub fn two_bone_ik(
    hip: [f32; 3],
    foot: [f32; 3],
    upper_len: f32,
    lower_len: f32,
    pole_direction: [f32; 3],
) -> IkSolution {
    let to_foot = sub(foot, hip);
    let dist_raw = length(to_foot);
    let max_reach = (upper_len + lower_len) * 0.999;
    let min_reach = (upper_len - lower_len).abs() * 1.001 + 1e-4;
    let dist = dist_raw.clamp(min_reach, max_reach);
    let clamped = (dist - dist_raw).abs() > 1e-6;
    let dir = if dist_raw > 1e-9 {
        scale(to_foot, 1.0 / dist_raw)
    } else {
        [0.0, -1.0, 0.0]
    };
    // Law of cosines: distance from hip along dir to knee plane.
    let a = (upper_len * upper_len - lower_len * lower_len + dist * dist) / (2.0 * dist);
    let h = (upper_len * upper_len - a * a).max(0.0).sqrt();
    // Bend direction: pole component perpendicular to dir.
    let pole = sub(pole_direction, scale(dir, dot(pole_direction, dir)));
    let pole_len = length(pole);
    let bend_dir = if pole_len > 1e-9 {
        scale(pole, 1.0 / pole_len)
    } else {
        [0.0, 0.0, 1.0]
    };
    let knee = add(add(hip, scale(dir, a)), scale(bend_dir, h));
    let hip_angle = (a / upper_len.max(1e-6)).clamp(-1.0, 1.0).acos();
    let knee_angle = ((upper_len * upper_len + lower_len * lower_len - dist * dist)
        / (2.0 * upper_len * lower_len).max(1e-9))
    .clamp(-1.0, 1.0)
    .acos();
    IkSolution {
        knee,
        hip_angle_rad: hip_angle,
        knee_angle_rad: knee_angle,
        clamped,
    }
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn length(a: [f32; 3]) -> f32 {
    dot(a, a).sqrt()
}
