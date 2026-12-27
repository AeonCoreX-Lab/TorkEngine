//! Octahedral direction parameterisation for 3D cascade probes.
//!
//! A probe stores its rays on a square grid over the unfolded
//! octahedron (the `oct` mapping surveyed by Cigolle et al., "A
//! Survey of Efficient Representations for Independent Unit Vectors",
//! JCGT 3(2), 2014): divide a unit direction by `|x|+|y|+|z|` to land
//! on the octahedron, then fold the lower hemisphere out into the
//! corners of the `[-1,1]^2` square. Decoding is the inverse fold.
//!
//! Why this grid suits radiance cascades: doubling the grid
//! resolution per cascade level quadruples the ray count (2x per
//! octahedral axis), which is exactly the 3D angular branching the
//! penumbra condition wants while probe spacing doubles (1/8 the
//! probes, so each higher 3D level holds half the rays of the one
//! below). Subdivision is also exact: texel `(i, j)` of a resolution
//! `n` grid covers precisely texels `(2i..2i+2, 2j..2j+2)` of the
//! resolution `2n` grid, so interval merging averages four true
//! child directions instead of resampling an arbitrary direction set.
//!
//! Own implementation from the published mapping; no external code.

use crate::math::{Vec2, Vec3};

fn sign_not_zero(v: f32) -> f32 {
    if v >= 0.0 {
        1.0
    } else {
        -1.0
    }
}

/// Encode a direction (need not be normalised) to octahedral
/// coordinates in `[-1, 1]^2`. The zero vector encodes as `(0, 0)`
/// (the +Z pole by convention).
pub fn octa_encode(dir: Vec3) -> Vec2 {
    let l1 = dir.x.abs() + dir.y.abs() + dir.z.abs();
    if l1 < 1e-12 {
        return Vec2::ZERO;
    }
    let mut e = Vec2::new(dir.x / l1, dir.y / l1);
    if dir.z < 0.0 {
        e = Vec2::new(
            (1.0 - e.y.abs()) * sign_not_zero(e.x),
            (1.0 - e.x.abs()) * sign_not_zero(e.y),
        );
    }
    e
}

/// Decode octahedral coordinates in `[-1, 1]^2` to a unit direction.
pub fn octa_decode(e: Vec2) -> Vec3 {
    let mut v = Vec3::new(e.x, e.y, 1.0 - e.x.abs() - e.y.abs());
    if v.z < 0.0 {
        let x = (1.0 - v.y.abs()) * sign_not_zero(v.x);
        let y = (1.0 - v.x.abs()) * sign_not_zero(v.y);
        v.x = x;
        v.y = y;
    }
    v.normalized()
}

/// Centre of texel `(i, j)` of a resolution-`res` octahedral grid,
/// in octahedral coordinates. Texels tile `[-1, 1]^2` uniformly.
pub fn octa_texel_center(i: usize, j: usize, res: usize) -> Vec2 {
    let res = res.max(1) as f32;
    Vec2::new(
        -1.0 + (i as f32 + 0.5) * 2.0 / res,
        -1.0 + (j as f32 + 0.5) * 2.0 / res,
    )
}

/// Unit direction of texel `(i, j)` of a resolution-`res` grid.
pub fn octa_direction(i: usize, j: usize, res: usize) -> Vec3 {
    octa_decode(octa_texel_center(i, j, res))
}

/// Flat ray index of texel `(i, j)` (row-major, `i` fastest).
pub fn octa_index(i: usize, j: usize, res: usize) -> usize {
    j * res + i
}

/// The four child texels of `(i, j)` in the doubled-resolution grid,
/// as flat indices into a `2 * res` grid. Their octahedral cells
/// exactly tile the parent's cell.
pub fn octa_children(i: usize, j: usize, res: usize) -> [usize; 4] {
    let child_res = res * 2;
    [
        octa_index(2 * i, 2 * j, child_res),
        octa_index(2 * i + 1, 2 * j, child_res),
        octa_index(2 * i, 2 * j + 1, child_res),
        octa_index(2 * i + 1, 2 * j + 1, child_res),
    ]
}

/// Bilinear sample weights over an octahedral grid for an arbitrary
/// direction: the four surrounding texels and their weights (summing
/// to 1). Coordinates clamp at the square's border, so directions
/// whose encoding falls on the fold seam blend against the edge
/// texels rather than wrapping to the opposite corner — a small,
/// documented seam error (see README limits); cascade merging does
/// not use this path, it averages exact children.
pub fn octa_bilinear(dir: Vec3, res: usize) -> [(usize, f32); 4] {
    let res = res.max(1);
    let e = octa_encode(dir);
    // Continuous texel coordinates: texel centres sit at integers.
    let gx = ((e.x + 1.0) * 0.5 * res as f32 - 0.5).clamp(0.0, (res - 1) as f32);
    let gy = ((e.y + 1.0) * 0.5 * res as f32 - 0.5).clamp(0.0, (res - 1) as f32);
    let i0 = gx.floor() as usize;
    let j0 = gy.floor() as usize;
    let i1 = (i0 + 1).min(res - 1);
    let j1 = (j0 + 1).min(res - 1);
    let fx = gx - i0 as f32;
    let fy = gy - j0 as f32;
    [
        (octa_index(i0, j0, res), (1.0 - fx) * (1.0 - fy)),
        (octa_index(i1, j0, res), fx * (1.0 - fy)),
        (octa_index(i0, j1, res), (1.0 - fx) * fy),
        (octa_index(i1, j1, res), fx * fy),
    ]
}
