//! Deterministic value noise and a curl-ish flow field: the curl
//! of a scalar potential gives divergence-free swirling motion for
//! smoke/embers without clumping.

fn hash3(x: i32, y: i32, z: i32, seed: u64) -> f32 {
    let mut h = seed
        ^ (x as i64 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (y as i64 as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ (z as i64 as u64).wrapping_mul(0x1656_6679_19E3_779F);
    h ^= h >> 29;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 32;
    (h >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// Trilinear value noise in [-1, 1].
pub fn value_noise(p: [f32; 3], seed: u64) -> f32 {
    let base = [p[0].floor(), p[1].floor(), p[2].floor()];
    let frac = [p[0] - base[0], p[1] - base[1], p[2] - base[2]];
    let (x0, y0, z0) = (base[0] as i32, base[1] as i32, base[2] as i32);
    let mut result = 0.0f32;
    // Trilinear interpolation over the 8 corners.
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
    result += front * (1.0 - sz) + back * sz;
    result
}

/// Curl-ish flow: finite-difference curl of a 3-component potential
/// built from offset noise samples. Approximately divergence-free.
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
