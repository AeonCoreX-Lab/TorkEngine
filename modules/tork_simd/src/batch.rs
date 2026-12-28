//! Batch kernels. `wide::f32x8` lowers to AVX2 where the build
//! enables it (`-C target-cpu=...`), SSE2 pairs on baseline x86_64,
//! and NEON pairs on aarch64 (always enabled there). Scalar twins
//! are the correctness reference and the benchmark baseline; they
//! are real code, not stubs.

use crate::soa::Soa3;
use wide::f32x8;

#[inline]
fn load8(s: &[f32]) -> f32x8 {
    f32x8::from(<[f32; 8]>::try_from(s).unwrap())
}

fn chunks8(len: usize) -> (usize, usize) {
    (len / 8 * 8, len % 8)
}

/// pos += vel * dt, eight entities at a time.
pub fn integrate(pos: &mut Soa3, vel: &Soa3, dt: f32) {
    assert!(pos.is_consistent() && vel.is_consistent() && pos.len() == vel.len());
    let (main, _) = chunks8(pos.len());
    let dtv = f32x8::splat(dt);
    for axis in 0..3 {
        let (p, v) = match axis {
            0 => (&mut pos.x, &vel.x),
            1 => (&mut pos.y, &vel.y),
            _ => (&mut pos.z, &vel.z),
        };
        let mut i = 0;
        while i < main {
            let pv = load8(&p[i..i + 8]);
            let vv = load8(&v[i..i + 8]);
            p[i..i + 8].copy_from_slice(&(pv + vv * dtv).to_array());
            i += 8;
        }
        for j in main..p.len() {
            p[j] += v[j] * dt;
        }
    }
}

pub fn integrate_scalar(pos: &mut Soa3, vel: &Soa3, dt: f32) {
    assert!(pos.is_consistent() && vel.is_consistent() && pos.len() == vel.len());
    for i in 0..pos.len() {
        pos.x[i] += vel.x[i] * dt;
        pos.y[i] += vel.y[i] * dt;
        pos.z[i] += vel.z[i] * dt;
    }
}

/// Squared distance from every point to `target` (perception /
/// ecosystem neighbour queries without a sqrt per entity).
pub fn distance2_batch(points: &Soa3, target: [f32; 3], out: &mut [f32]) {
    assert!(points.is_consistent() && out.len() >= points.len());
    let (main, _) = chunks8(points.len());
    let (tx, ty, tz) = (f32x8::splat(target[0]), f32x8::splat(target[1]), f32x8::splat(target[2]));
    let mut i = 0;
    while i < main {
        let dx = load8(&points.x[i..i + 8]) - tx;
        let dy = load8(&points.y[i..i + 8]) - ty;
        let dz = load8(&points.z[i..i + 8]) - tz;
        out[i..i + 8].copy_from_slice(&(dx * dx + dy * dy + dz * dz).to_array());
        i += 8;
    }
    for j in main..points.len() {
        let dx = points.x[j] - target[0];
        let dy = points.y[j] - target[1];
        let dz = points.z[j] - target[2];
        out[j] = dx * dx + dy * dy + dz * dz;
    }
}

pub fn distance2_scalar(points: &Soa3, target: [f32; 3], out: &mut [f32]) {
    assert!(points.is_consistent() && out.len() >= points.len());
    for i in 0..points.len() {
        let dx = points.x[i] - target[0];
        let dy = points.y[i] - target[1];
        let dz = points.z[i] - target[2];
        out[i] = dx * dx + dy * dy + dz * dz;
    }
}

/// glam interop: transform AoS points by a Mat4. Vec3A/Mat4 use
/// 128-bit SIMD storage on x86_64 (SSE2) and aarch64 (NEON).
pub fn transform_points(points: &[glam::Vec3A], m: glam::Mat4, out: &mut [glam::Vec3A]) {
    assert!(out.len() >= points.len());
    for (p, o) in points.iter().zip(out.iter_mut()) {
        *o = m.transform_point3a(*p);
    }
}
