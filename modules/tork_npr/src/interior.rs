//! Interior mapping: fake room interiors behind flat window quads.
//! For each window fragment, cast the view ray into a unit box
//! behind the quad, take the first interior face it hits, and use
//! that face's UV to sample a room atlas. This module is the CPU
//! reference for the ray/box maths and the deterministic per-window
//! room choice; the GPU version is the same algebra in a shader.

use crate::vec3::{clamp01, finite, Vec3};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoomFace {
    Back,
    Left,
    Right,
    Floor,
    Ceiling,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InteriorHit {
    pub face: RoomFace,
    /// UV on the hit face, both in `[0, 1]`.
    pub uv: (f32, f32),
    /// Distance along the (normalised) ray to the interior face.
    pub distance: f32,
    /// Deterministic room variant chosen for this window.
    pub room: u32,
}

/// Deterministic room choice from a window's grid coordinate, so
/// neighbouring windows show different rooms but the choice is
/// stable across frames and runs (splitmix-style integer hash).
pub fn room_for_window(cell_x: i32, cell_y: i32, seed: u32, room_count: u32) -> u32 {
    if room_count == 0 {
        return 0;
    }
    let mut h = (cell_x as u32).wrapping_mul(0x9E37_79B1)
        ^ (cell_y as u32).wrapping_mul(0x85EB_CA6B)
        ^ seed.wrapping_mul(0xC2B2_AE35);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h % room_count
}

/// Map a face UV into an atlas cell: `cols x rows` rooms, `room`
/// selects the cell in row-major order.
pub fn atlas_uv(uv: (f32, f32), room: u32, cols: u32, rows: u32) -> (f32, f32) {
    let cols = cols.max(1);
    let rows = rows.max(1);
    let cell = room % (cols * rows);
    let cx = (cell % cols) as f32;
    let cy = (cell / cols) as f32;
    (
        (cx + clamp01(uv.0)) / cols as f32,
        (cy + clamp01(uv.1)) / rows as f32,
    )
}

/// Intersect a view ray with the interior of the unit box
/// `[-0.5, 0.5]^3`. `origin` is the window fragment position in
/// box-local space (on the front face, `z = -0.5` by convention,
/// looking toward `+z` into the room); `dir` points into the room.
/// Returns the first interior face hit, or `None` if the ray
/// leaves through the front (viewer behind the window plane).
pub fn trace_room(origin: Vec3, dir: Vec3) -> Option<InteriorHit> {
    let d = dir.normalize_or(Vec3::new(0.0, 0.0, 1.0));
    let o = Vec3::new(
        crate::vec3::clamp(origin.x, -0.5, 0.5),
        crate::vec3::clamp(origin.y, -0.5, 0.5),
        crate::vec3::clamp(origin.z, -0.5, 0.5),
    );
    // Slab test against the box; we want the exit point from inside.
    let axes = [
        (o.x, d.x, RoomFace::Left, RoomFace::Right),
        (o.y, d.y, RoomFace::Floor, RoomFace::Ceiling),
        (o.z, d.z, RoomFace::Back, RoomFace::Back),
    ];
    let mut best_t = f32::INFINITY;
    let mut best_face = RoomFace::Back;
    for (i, (oo, dd, neg_face, pos_face)) in axes.iter().enumerate() {
        if dd.abs() < 1e-6 {
            continue;
        }
        // Front face (z = -0.5, the window itself) is not a room face.
        let (bound, face) = if *dd > 0.0 {
            (0.5, *pos_face)
        } else {
            if i == 2 {
                continue; // heading out of the window
            }
            (-0.5, *neg_face)
        };
        let t = (bound - oo) / dd;
        if t > 1e-6 && t < best_t {
            best_t = t;
            best_face = face;
        }
    }
    if !best_t.is_finite() {
        return None;
    }
    let p = o.add(d.scale(best_t));
    let uv = match best_face {
        RoomFace::Back => (clamp01(p.x + 0.5), clamp01(p.y + 0.5)),
        RoomFace::Left | RoomFace::Right => (clamp01(p.z + 0.5), clamp01(p.y + 0.5)),
        RoomFace::Floor | RoomFace::Ceiling => (clamp01(p.x + 0.5), clamp01(p.z + 0.5)),
    };
    Some(InteriorHit { face: best_face, uv, distance: finite(best_t), room: 0 })
}

/// Convenience: trace + deterministic room selection in one call.
pub fn sample_room(
    origin: Vec3,
    dir: Vec3,
    cell_x: i32,
    cell_y: i32,
    seed: u32,
    room_count: u32,
) -> Option<InteriorHit> {
    let mut hit = trace_room(origin, dir)?;
    hit.room = room_for_window(cell_x, cell_y, seed, room_count);
    Some(hit)
}
