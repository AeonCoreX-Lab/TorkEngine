//! Body forces: thermal buoyancy and vorticity confinement.

use crate::grid::FlowGrid;
use crate::math::Vec3;

/// Hot (excess-temperature) fluid rises, dense smoke sinks:
/// `a_y = buoyancy_temperature * (T - ambient) - buoyancy_density * density`.
pub(crate) fn apply_buoyancy(grid: &mut FlowGrid, dt: f32) {
    let s = grid.settings;
    for i in 0..grid.velocity.len() {
        if grid.obstacle[i] {
            continue;
        }
        let a = s.buoyancy_temperature * (grid.temperature[i] - s.ambient_temperature)
            - s.buoyancy_density * grid.density[i];
        grid.velocity[i].y += a * dt;
    }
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
    let [nx, ny, nz] = grid.dims;
    let h = grid.cell_size;
    let n = nx * ny * nz;
    let mut curl = vec![Vec3::ZERO; n];
    let vel = |grid: &FlowGrid, x: i32, y: i32, z: i32| -> Vec3 {
        if grid.in_bounds(x, y, z) {
            let i = grid.idx(x as usize, y as usize, z as usize);
            if grid.obstacle[i] {
                Vec3::ZERO
            } else {
                grid.velocity[i]
            }
        } else {
            Vec3::ZERO
        }
    };
    for z in 0..nz {
        for y in 0..ny {
            for x in 0..nx {
                let (x, y, z) = (x as i32, y as i32, z as i32);
                let dvx_dy = (vel(grid, x, y + 1, z).x - vel(grid, x, y - 1, z).x) / (2.0 * h);
                let dvx_dz = (vel(grid, x, y, z + 1).x - vel(grid, x, y, z - 1).x) / (2.0 * h);
                let dvy_dx = (vel(grid, x + 1, y, z).y - vel(grid, x - 1, y, z).y) / (2.0 * h);
                let dvy_dz = (vel(grid, x, y, z + 1).y - vel(grid, x, y, z - 1).y) / (2.0 * h);
                let dvz_dx = (vel(grid, x + 1, y, z).z - vel(grid, x - 1, y, z).z) / (2.0 * h);
                let dvz_dy = (vel(grid, x, y + 1, z).z - vel(grid, x, y - 1, z).z) / (2.0 * h);
                let i = grid.idx(x as usize, y as usize, z as usize);
                curl[i] = Vec3::new(dvz_dy - dvy_dz, dvx_dz - dvz_dx, dvy_dx - dvx_dy);
            }
        }
    }
    let dims = grid.dims;
    let mag = |x: i32, y: i32, z: i32| -> f32 {
        if x >= 0 && y >= 0 && z >= 0
            && (x as usize) < dims[0] && (y as usize) < dims[1] && (z as usize) < dims[2]
        {
            curl[(z as usize * dims[1] + y as usize) * dims[0] + x as usize].length()
        } else {
            0.0
        }
    };
    for z in 0..nz {
        for y in 0..ny {
            for x in 0..nx {
                let i = grid.idx(x, y, z);
                if grid.obstacle[i] {
                    continue;
                }
                let (x, y, z) = (x as i32, y as i32, z as i32);
                let eta = Vec3::new(
                    (mag(x + 1, y, z) - mag(x - 1, y, z)) / (2.0 * h),
                    (mag(x, y + 1, z) - mag(x, y - 1, z)) / (2.0 * h),
                    (mag(x, y, z + 1) - mag(x, y, z - 1)) / (2.0 * h),
                );
                let normal = eta.normalized();
                if normal == Vec3::ZERO {
                    continue;
                }
                let force = normal.cross(curl[i]) * (strength * h);
                grid.velocity[i] = grid.velocity[i] + force * dt;
            }
        }
    }
}
