//! Octahedral impostor directions.
//!
//! An impostor atlas stores renders of a character from directions
//! on a sphere. Octahedral mapping folds that sphere into a square
//! UV space: encode the view direction, pick the nearest atlas
//! frame. Y is up.

fn sign(v: f32) -> f32 {
    if v >= 0.0 {
        1.0
    } else {
        -1.0
    }
}

fn normalize3(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 1e-12 {
        [v[0] / l, v[1] / l, v[2] / l]
    } else {
        [0.0, 1.0, 0.0]
    }
}

/// Encode a direction as octahedral UV in 0..1. The input need not
/// be normalised; the zero vector encodes as straight up.
pub fn octa_encode(dir: [f32; 3]) -> [f32; 2] {
    let d = normalize3(dir);
    let inv = 1.0 / (d[0].abs() + d[1].abs() + d[2].abs());
    let (mut px, py, mut pz) = (d[0] * inv, d[1] * inv, d[2] * inv);
    if py < 0.0 {
        let (ox, oz) = (px, pz);
        px = (1.0 - oz.abs()) * sign(ox);
        pz = (1.0 - ox.abs()) * sign(oz);
    }
    [px * 0.5 + 0.5, pz * 0.5 + 0.5]
}

/// Decode octahedral UV back to a unit direction.
pub fn octa_decode(uv: [f32; 2]) -> [f32; 3] {
    let mut px = uv[0] * 2.0 - 1.0;
    let mut pz = uv[1] * 2.0 - 1.0;
    let py = 1.0 - px.abs() - pz.abs();
    if py < 0.0 {
        let (ox, oz) = (px, pz);
        px = (1.0 - oz.abs()) * sign(ox);
        pz = (1.0 - ox.abs()) * sign(oz);
    }
    normalize3([px, py, pz])
}

/// Nearest atlas frame (column, row) for an octahedral UV in a
/// `cols` x `rows` impostor grid.
pub fn grid_frame(uv: [f32; 2], cols: u32, rows: u32) -> (u32, u32) {
    let col = (uv[0].clamp(0.0, 1.0) * cols as f32) as u32;
    let row = (uv[1].clamp(0.0, 1.0) * rows as f32) as u32;
    (col.min(cols.saturating_sub(1)), row.min(rows.saturating_sub(1)))
}
