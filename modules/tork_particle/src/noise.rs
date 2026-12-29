//! Deterministic value noise and a curl-ish flow field: the curl
//! of a scalar potential gives divergence-free swirling motion for
//! smoke/embers without clumping.
//!
//! The lattice hash is deliberately 32-bit integer arithmetic
//! (wrapping multiplies + xorshift finaliser) so the GLSL port in
//! `gpu/shaders/particle_integrate.glsl` reproduces it bit-for-bit
//! with `uint` ops — CPU and GPU curl forces are the same field,
//! not two similar ones. Only the low 32 bits of `seed` (folded
//! with the high half) participate.

fn hash3(x: i32, y: i32, z: i32, seed: u64) -> f32 {
    let seed32 = (seed as u32) ^ ((seed >> 32) as u32);
    let mut h = seed32
        ^ (x as u32).wrapping_mul(0x9E37_79B1)
        ^ (y as u32).wrapping_mul(0x85EB_CA77)
        ^ (z as u32).wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7FEB_352D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846C_A68B);
    h ^= h >> 16;
    // Top 24 bits -> [0, 1) exactly representable, then [-1, 1).
    (h >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// Trilinear value noise in [-1, 1].
pub fn value_noise(p: [f32; 3], seed: u64) -> f32 {
    let base = [p[0].floor(), p[1].floor(), p[2].floor()];
    let frac = [p[0] - base[0], p[1] - base[1], p[2] - base[2]];
    let (x0, y0, z0) = (base[0] as i32, base[1] as i32, base[2] as i32);
    let mut corners = [[0.0f32; 2]; 4];
    for dz in 0..2 {
        for dy in 0..2 {
            let a = hash3(x0, y0 + dy, z0 + dz, seed);
            let b = hash3(x0 + 1, y0 + dy, z0 + dz, seed);
            corners[(dz * 2 + dy) as usize] = [a, b];
        }
    }
    let sx = smooth(frac[0]);
    let sy = smooth(frac[1]);
    let sz = smooth(frac[2]);
    let mut rows = [0.0f32; 4];
    for i in 0..4 {
        rows[i] = corners[i][0] * (1.0 - sx) + corners[i][1] * sx;
    }
    let front = rows[0] * (1.0 - sy) + rows[1] * sy;
    let back = rows[2] * (1.0 - sy) + rows[3] * sy;
    front * (1.0 - sz) + back * sz
}

/// Curl-ish flow: finite-difference curl of a 3-component potential
/// built from offset noise samples. Approximately divergence-free.
/// The GLSL port uses the identical offsets, epsilon and hash.
pub fn curl_flow(p: [f32; 3], scale: f32, seed: u64) -> [f32; 3] {
    let e = 0.1f32;
    let potential = |q: [f32; 3]| -> [f32; 3] {
        let s = [q[0] * scale, q[1] * scale, q[2] * scale];
        [
            value_noise(s, seed),
            value_noise([s[0] + 31.7, s[1] + 11.3, s[2] + 7.9], seed ^ 0xA5A5),
            value_noise([s[0] + 17.1, s[1] + 47.3, s[2] + 23.5], seed ^ 0x5A5A),
        ]
    };
    let dx = potential([p[0] + e, p[1], p[2]]);
    let dxn = potential([p[0] - e, p[1], p[2]]);
    let dy = potential([p[0], p[1] + e, p[2]]);
    let dyn_ = potential([p[0], p[1] - e, p[2]]);
    let dz = potential([p[0], p[1], p[2] + e]);
    let dzn = potential([p[0], p[1], p[2] - e]);
    let inv = 1.0 / (2.0 * e);
    // curl = (dPz/dy - dPy/dz, dPx/dz - dPz/dx, dPy/dx - dPx/dy)
    [
        ((dy[2] - dyn_[2]) - (dz[1] - dzn[1])) * inv,
        ((dz[0] - dzn[0]) - (dx[2] - dxn[2])) * inv,
        ((dx[1] - dxn[1]) - (dy[0] - dyn_[0])) * inv,
    ]
}
