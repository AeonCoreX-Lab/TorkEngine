//! Semi-Lagrangian advection (Stam 1999): trace each cell centre
//! backwards through the velocity field and trilinearly sample
//! the old field there. Unconditionally stable (the price is
//! numerical diffusion, which the dissipation settings make
//! explicit anyway). Slab-parallel: each output cell samples the
//! previous field only. Targets are reused scratch buffers,
//! swapped with the live fields, so stepping allocates nothing.

use crate::grid::FlowGrid;
use crate::math::Vec3;
use crate::parallel::{run_slabs, run_slabs2};

/// Advect velocity by itself.
pub(crate) fn advect_velocity(grid: &mut FlowGrid, dt: f32) {
    let dims = grid.dims;
    let slab = dims[0] * dims[1];
    let threads = grid.effective_threads();
    let mut next = std::mem::take(&mut grid.scratch_velocity);
    {
        let grid = &*grid;
        run_slabs(&mut next, dims[2], threads, |z0, chunk| {
            let base = z0 * slab;
            let mut j = 0;
            for z in z0..z0 + chunk.len() / slab {
                for y in 0..dims[1] {
                    for x in 0..dims[0] {
                        chunk[j] = if grid.obstacle[base + j] {
                            Vec3::ZERO
                        } else {
                            grid.sample_velocity_grid(backtrace(grid, x, y, z, dt))
                        };
                        j += 1;
                    }
                }
            }
        });
    }
    std::mem::swap(&mut grid.velocity, &mut next);
    grid.scratch_velocity = next;
}

/// Advect density and temperature through the (already updated)
/// velocity field.
pub(crate) fn advect_scalars(grid: &mut FlowGrid, dt: f32) {
    let dims = grid.dims;
    let slab = dims[0] * dims[1];
    let threads = grid.effective_threads();
    let ambient = grid.settings.ambient_temperature;
    let mut next_density = std::mem::take(&mut grid.scratch_density);
    let mut next_temperature = std::mem::take(&mut grid.scratch_temperature);
    {
        let grid = &*grid;
        run_slabs2(
            &mut next_density,
            &mut next_temperature,
            dims[2],
            threads,
            |z0, density_chunk, temperature_chunk| {
                let base = z0 * slab;
                let mut j = 0;
                for z in z0..z0 + density_chunk.len() / slab {
                    for y in 0..dims[1] {
                        for x in 0..dims[0] {
                            if grid.obstacle[base + j] {
                                density_chunk[j] = 0.0;
                                temperature_chunk[j] = ambient;
                            } else {
                                let back = backtrace(grid, x, y, z, dt);
                                // Density inside an obstacle reads
                                // as zero, so smoke cannot be pulled
                                // through a solid cell.
                                density_chunk[j] =
                                    grid.sample_scalar(&grid.density, back, true);
                                temperature_chunk[j] =
                                    grid.sample_scalar(&grid.temperature, back, false);
                            }
                            j += 1;
                        }
                    }
                }
            },
        );
    }
    std::mem::swap(&mut grid.density, &mut next_density);
    std::mem::swap(&mut grid.temperature, &mut next_temperature);
    grid.scratch_density = next_density;
    grid.scratch_temperature = next_temperature;
}

/// Grid-space position that arrives at cell (x, y, z) after `dt`.
fn backtrace(grid: &FlowGrid, x: usize, y: usize, z: usize, dt: f32) -> Vec3 {
    let i = grid.idx(x, y, z);
    let center = Vec3::new(x as f32, y as f32, z as f32);
    center - grid.velocity[i] * (dt / grid.cell_size)
}
