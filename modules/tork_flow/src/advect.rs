//! Semi-Lagrangian advection: trace each cell centre backwards
//! through the velocity field and trilinearly sample the old field
//! there. Unconditionally stable (the price is numerical diffusion,
//! which the dissipation settings make explicit anyway).

use crate::grid::FlowGrid;
use crate::math::Vec3;

/// Advect velocity by itself.
pub(crate) fn advect_velocity(grid: &mut FlowGrid, dt: f32) {
    let [nx, ny, nz] = grid.dims;
    let mut next = vec![Vec3::ZERO; nx * ny * nz];
    for z in 0..nz {
        for y in 0..ny {
            for x in 0..nx {
                let i = grid.idx(x, y, z);
                if grid.obstacle[i] {
                    continue;
                }
                let back = backtrace(grid, x, y, z, dt);
                next[i] = grid.sample_velocity_grid(back);
            }
        }
    }
    grid.velocity = next;
}

/// Advect density and temperature through the (already updated)
/// velocity field.
pub(crate) fn advect_scalars(grid: &mut FlowGrid, dt: f32) {
    let [nx, ny, nz] = grid.dims;
    let mut next_density = vec![0.0f32; nx * ny * nz];
    let mut next_temperature = vec![grid.settings.ambient_temperature; nx * ny * nz];
    for z in 0..nz {
        for y in 0..ny {
            for x in 0..nx {
                let i = grid.idx(x, y, z);
                if grid.obstacle[i] {
                    continue;
                }
                let back = backtrace(grid, x, y, z, dt);
                // Density inside an obstacle reads as zero, so smoke
                // cannot be pulled through a solid cell.
                next_density[i] = grid.sample_scalar(&grid.density, back, true);
                next_temperature[i] = grid.sample_scalar(&grid.temperature, back, false);
            }
        }
    }
    grid.density = next_density;
    grid.temperature = next_temperature;
}

/// Grid-space position that arrives at cell (x, y, z) after `dt`.
fn backtrace(grid: &FlowGrid, x: usize, y: usize, z: usize, dt: f32) -> Vec3 {
    let i = grid.idx(x, y, z);
    let center = Vec3::new(x as f32, y as f32, z as f32);
    center - grid.velocity[i] * (dt / grid.cell_size)
}
