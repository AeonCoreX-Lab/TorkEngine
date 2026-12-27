//! Body forces: thermal buoyancy and vorticity confinement.
//! Both are slab-parallel (see `parallel`): each output cell is
//! computed from the previous field only.

use crate::grid::{index, velocity_or_zero, FlowGrid};
use crate::math::Vec3;
use crate::parallel::run_slabs;

/// Hot (excess-temperature) fluid rises, dense smoke sinks:
/// `a_y = buoyancy_temperature * (T - ambient) - buoyancy_density * density`
/// (Fedkiw, Stam & Jensen 2001, eq. 7 in their notation).
pub(crate) fn apply_buoyancy(grid: &mut FlowGrid, dt: f32) {
    let s = grid.settings;
    let nz = grid.dims[2];
    let slab = grid.dims[0] * grid.dims[1];
    let threads = grid.effective_threads();
    let FlowGrid {
        velocity,
        temperature,
        density,
        obstacle,
        ..
    } = grid;
    run_slabs(velocity, nz, threads, |z0, chunk| {
        let base = z0 * slab;
        for (j, v) in chunk.iter_mut().enumerate() {
            let i = base + j;
            if obstacle[i] {
                continue;
            }
            let a = s.buoyancy_temperature * (temperature[i] - s.ambient_temperature)
                - s.buoyancy_density * density[i];
            v.y += a * dt;
        }
    });
}

/// Vorticity confinement (Fedkiw, Stam & Jensen 2001): put back the
/// small-scale swirl semi-Lagrangian advection dissipates, with
/// force `eps * h * (N x omega)` where omega is the curl of
/// velocity and N points toward increasing |omega|.
pub(crate) fn apply_vorticity_confinement(grid: &mut FlowGrid, dt: f32) {
    let strength = grid.settings.vorticity_strength;
    if strength == 0.0 {
        return;
    }
    let dims = grid.dims;
    let nz = dims[2];
    let slab = dims[0] * dims[1];
    let h = grid.cell_size;
    let threads = grid.effective_threads();

    // Curl of the current velocity field into reused scratch.
    let mut curl = std::mem::take(&mut grid.scratch_curl);
    {
        let velocity = &grid.velocity;
        let obstacle = &grid.obstacle;
        run_slabs(&mut curl, nz, threads, |z0, chunk| {
            let vel = |x: i32, y: i32, z: i32| {
                velocity_or_zero(velocity, obstacle, dims, x, y, z)
            };
            let mut j = 0;
            for z in z0..z0 + chunk.len() / slab {
                for y in 0..dims[1] {
                    for x in 0..dims[0] {
                        let (x, y, z) = (x as i32, y as i32, z as i32);
                        let dvx_dy = (vel(x, y + 1, z).x - vel(x, y - 1, z).x) / (2.0 * h);
                        let dvx_dz = (vel(x, y, z + 1).x - vel(x, y, z - 1).x) / (2.0 * h);
                        let dvy_dx = (vel(x + 1, y, z).y - vel(x - 1, y, z).y) / (2.0 * h);
                        let dvy_dz = (vel(x, y, z + 1).y - vel(x, y, z - 1).y) / (2.0 * h);
                        let dvz_dx = (vel(x + 1, y, z).z - vel(x - 1, y, z).z) / (2.0 * h);
                        let dvz_dy = (vel(x, y + 1, z).z - vel(x, y - 1, z).z) / (2.0 * h);
                        chunk[j] =
                            Vec3::new(dvz_dy - dvy_dz, dvx_dz - dvz_dx, dvy_dx - dvx_dy);
                        j += 1;
                    }
                }
            }
        });
    }

    // Confinement force from the curl-magnitude gradient.
    let mag = |x: i32, y: i32, z: i32| -> f32 {
        if x >= 0
            && y >= 0
            && z >= 0
            && (x as usize) < dims[0]
            && (y as usize) < dims[1]
            && (z as usize) < dims[2]
        {
            curl[index(dims, x as usize, y as usize, z as usize)].length()
        } else {
            0.0
        }
    };
    let FlowGrid {
        velocity, obstacle, ..
    } = grid;
    run_slabs(velocity, nz, threads, |z0, chunk| {
        let base = z0 * slab;
        let mut j = 0;
        for z in z0..z0 + chunk.len() / slab {
            for y in 0..dims[1] {
                for x in 0..dims[0] {
                    let i = base + j;
                    if !obstacle[i] {
                        let (x, y, z) = (x as i32, y as i32, z as i32);
                        let eta = Vec3::new(
                            (mag(x + 1, y, z) - mag(x - 1, y, z)) / (2.0 * h),
                            (mag(x, y + 1, z) - mag(x, y - 1, z)) / (2.0 * h),
                            (mag(x, y, z + 1) - mag(x, y, z - 1)) / (2.0 * h),
                        );
                        let normal = eta.normalized();
                        if normal != Vec3::ZERO {
                            let force = normal.cross(curl[i]) * (strength * h);
                            chunk[j] = chunk[j] + force * dt;
                        }
                    }
                    j += 1;
                }
            }
        }
    });
    grid.scratch_curl = curl;
}
