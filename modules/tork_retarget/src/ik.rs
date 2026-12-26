//! Inverse kinematics over joint positions: FABRIK for arbitrary
//! chains and an analytic two-bone solver (arm/leg) with a pole
//! vector. Both preserve segment lengths exactly; an unreachable
//! target stretches the chain straight toward it instead of failing.
//!
//! These solvers work on positions. Turning solved positions back
//! into bone rotations is [`rotations_for_chain`].

use crate::math::{Quat, Vec3};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IkResult {
    pub iterations: usize,
    /// Distance from the solved end effector to the target.
    pub error: f32,
    pub reached: bool,
}

/// Solve a chain of joint positions (root first, end effector last)
/// with FABRIK (Aristidou & Lasenby, 2011). The root stays fixed.
/// `positions` is updated in place; segment lengths are preserved.
pub fn solve_fabrik(
    positions: &mut [Vec3],
    target: Vec3,
    tolerance: f32,
    max_iterations: usize,
) -> IkResult {
    let n = positions.len();
    if n < 2 {
        return IkResult { iterations: 0, error: 0.0, reached: n == 1 };
    }
    let lengths: Vec<f32> =
        (0..n - 1).map(|i| positions[i].distance(positions[i + 1])).collect();
    let total: f32 = lengths.iter().sum();
    let root = positions[0];

    if root.distance(target) > total {
        // Unreachable: stretch straight toward the target.
        let dir = (target - root).normalized();
        let mut acc = root;
        for i in 1..n {
            acc = acc + dir * lengths[i - 1];
            positions[i] = acc;
        }
        let error = positions[n - 1].distance(target);
        return IkResult { iterations: 0, error, reached: false };
    }

    let mut iterations = 0;
    let mut error = positions[n - 1].distance(target);
    while error > tolerance && iterations < max_iterations {
        iterations += 1;
        // Forward pass: pin end effector to target, walk to root.
        positions[n - 1] = target;
        for i in (0..n - 1).rev() {
            let dir = (positions[i] - positions[i + 1]).normalized();
            let dir = if dir == Vec3::ZERO { Vec3::new(0.0, 1.0, 0.0) } else { dir };
            positions[i] = positions[i + 1] + dir * lengths[i];
        }
        // Backward pass: pin root, walk to end effector.
        positions[0] = root;
        for i in 1..n {
            let dir = (positions[i] - positions[i - 1]).normalized();
            let dir = if dir == Vec3::ZERO { Vec3::new(0.0, 1.0, 0.0) } else { dir };
            positions[i] = positions[i - 1] + dir * lengths[i - 1];
        }
        error = positions[n - 1].distance(target);
    }
    IkResult { iterations, error, reached: error <= tolerance }
}

/// Analytic two-bone IK. Returns the solved `(mid, end)` positions;
/// `end` is clamped to the reachable sphere, `mid` bends toward
/// `pole`. Segment lengths `|root-mid|` and `|mid-end|` are preserved.
pub fn solve_two_bone(root: Vec3, mid: Vec3, end: Vec3, target: Vec3, pole: Vec3) -> (Vec3, Vec3) {
    let l1 = root.distance(mid);
    let l2 = mid.distance(end);
    let to_target = target - root;
    let dist = to_target.length().clamp(1e-6, (l1 + l2) * 0.9999);
    // Also respect the inner dead zone when one segment dominates.
    let dist = dist.max((l1 - l2).abs() * 1.0001 + 1e-6);
    let dir = to_target.normalized();
    let solved_end = root + dir * dist;

    // Law of cosines: distance along dir from root to mid's projection.
    let a = (l1 * l1 - l2 * l2 + dist * dist) / (2.0 * dist);
    let h = (l1 * l1 - a * a).max(0.0).sqrt();
    // Bend direction: component of (pole - root) perpendicular to dir.
    let pole_vec = pole - root;
    let bend = (pole_vec - dir * pole_vec.dot(dir)).normalized();
    let bend = if bend == Vec3::ZERO {
        // Pole on the axis: pick any perpendicular.
        let seed = if dir.x.abs() < 0.9 { Vec3::new(1.0, 0.0, 0.0) } else { Vec3::new(0.0, 1.0, 0.0) };
        (seed - dir * seed.dot(dir)).normalized()
    } else {
        bend
    };
    let solved_mid = root + dir * a + bend * h;
    (solved_mid, solved_end)
}

/// World-space rotation corrections that swing each bone of a chain
/// from its current direction to the solved direction. `current` and
/// `solved` are joint positions root→tip (same length); the returned
/// quaternion per bone (except the tip, which has no outgoing
/// segment) premultiplies that bone's world rotation. Twist about
/// the bone axis is not preserved — this is the standard cheap
/// position-to-rotation conversion, adequate for limb aiming.
pub fn rotations_for_chain(current: &[Vec3], solved: &[Vec3]) -> Vec<Quat> {
    let n = current.len().min(solved.len());
    (0..n.saturating_sub(1))
        .map(|i| {
            Quat::from_to(
                (current[i + 1] - current[i]).normalized(),
                (solved[i + 1] - solved[i]).normalized(),
            )
        })
        .collect()
}
