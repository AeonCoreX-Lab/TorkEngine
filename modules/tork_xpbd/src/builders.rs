//! Ready-made bodies: rope, cable, chain, flag/cloth, soft-body box.
//! All return particle indices so callers can pin/attach/render.

use crate::solver::XpbdWorld;
use crate::vec3::Vec3;

/// Compliance presets (m/N). Rigid chain ~0, cable stretchy.
pub const COMPLIANCE_RIGID: f32 = 0.0;
pub const COMPLIANCE_CHAIN: f32 = 1e-7;
pub const COMPLIANCE_ROPE: f32 = 1e-5;
pub const COMPLIANCE_CABLE: f32 = 1e-3;
pub const COMPLIANCE_CLOTH: f32 = 1e-6;
pub const COMPLIANCE_SOFT: f32 = 1e-4;

/// Straight particle line from `start` along `dir`, linked in series.
/// Extra skip-one bending constraints keep it from folding sharply.
pub fn rope(
    world: &mut XpbdWorld,
    start: Vec3,
    dir: Vec3,
    segments: usize,
    segment_len: f32,
    mass_per_particle: f32,
    compliance: f32,
) -> Vec<usize> {
    let d = dir * (segment_len / dir.length().max(1e-9));
    let mut ids = Vec::with_capacity(segments + 1);
    for i in 0..=segments {
        ids.push(world.add_particle(start + d * i as f32, mass_per_particle));
    }
    for w in ids.windows(2) {
        world.add_distance(w[0], w[1], compliance);
    }
    // Bending resistance (skip-one links, softer).
    for w in ids.windows(3) {
        world.add_distance(w[0], w[2], compliance * 50.0 + 1e-5);
    }
    ids
}

/// Flag/cloth grid in the XY plane from `origin`, pinned top row.
/// Structural + shear + bending constraints.
pub fn flag(
    world: &mut XpbdWorld,
    origin: Vec3,
    cols: usize,
    rows: usize,
    spacing: f32,
    mass_per_particle: f32,
    compliance: f32,
) -> Vec<usize> {
    let mut ids = Vec::with_capacity(cols * rows);
    for r in 0..rows {
        for c in 0..cols {
            let p = origin + Vec3::new(c as f32 * spacing, -(r as f32) * spacing, 0.0);
            ids.push(world.add_particle(p, mass_per_particle));
        }
    }
    let at = |c: usize, r: usize| ids[r * cols + c];
    for r in 0..rows {
        for c in 0..cols {
            if c + 1 < cols {
                world.add_distance(at(c, r), at(c + 1, r), compliance);
            }
            if r + 1 < rows {
                world.add_distance(at(c, r), at(c, r + 1), compliance);
            }
            if c + 1 < cols && r + 1 < rows {
                world.add_distance(at(c, r), at(c + 1, r + 1), compliance * 10.0);
                world.add_distance(at(c + 1, r), at(c, r + 1), compliance * 10.0);
            }
            if c + 2 < cols {
                world.add_distance(at(c, r), at(c + 2, r), compliance * 100.0 + 1e-5);
            }
            if r + 2 < rows {
                world.add_distance(at(c, r), at(c, r + 2), compliance * 100.0 + 1e-5);
            }
        }
    }
    for c in 0..cols {
        world.pin(at(c, 0));
    }
    ids
}

/// Soft-body box: 3D particle lattice with structural, shear and
/// bending links; volume is preserved approximately by the lattice
/// (diagonal links on every cell face + body diagonals).
pub fn soft_body_box(
    world: &mut XpbdWorld,
    origin: Vec3,
    nx: usize,
    ny: usize,
    nz: usize,
    spacing: f32,
    mass_per_particle: f32,
    compliance: f32,
) -> Vec<usize> {
    let mut ids = Vec::with_capacity(nx * ny * nz);
    for z in 0..nz {
        for y in 0..ny {
            for x in 0..nx {
                let p = origin
                    + Vec3::new(x as f32 * spacing, y as f32 * spacing, z as f32 * spacing);
                ids.push(world.add_particle(p, mass_per_particle));
            }
        }
    }
    let at = |x: usize, y: usize, z: usize| ids[(z * ny + y) * nx + x];
    for z in 0..nz {
        for y in 0..ny {
            for x in 0..nx {
                if x + 1 < nx {
                    world.add_distance(at(x, y, z), at(x + 1, y, z), compliance);
                }
                if y + 1 < ny {
                    world.add_distance(at(x, y, z), at(x, y + 1, z), compliance);
                }
                if z + 1 < nz {
                    world.add_distance(at(x, y, z), at(x, y, z + 1), compliance);
                }
                if x + 1 < nx && y + 1 < ny {
                    world.add_distance(at(x, y, z), at(x + 1, y + 1, z), compliance * 10.0);
                    world.add_distance(at(x + 1, y, z), at(x, y + 1, z), compliance * 10.0);
                }
                if x + 1 < nx && z + 1 < nz {
                    world.add_distance(at(x, y, z), at(x + 1, y, z + 1), compliance * 10.0);
                    world.add_distance(at(x + 1, y, z), at(x, y, z + 1), compliance * 10.0);
                }
                if y + 1 < ny && z + 1 < nz {
                    world.add_distance(at(x, y, z), at(x, y + 1, z + 1), compliance * 10.0);
                    world.add_distance(at(x, y + 1, z), at(x, y, z + 1), compliance * 10.0);
                }
            }
        }
    }
    ids
}
