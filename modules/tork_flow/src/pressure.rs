//! Pressure projection: Jacobi-solve the Poisson equation for
//! pressure and subtract its gradient, making velocity
//! (approximately) divergence-free. Obstacles and domain walls are
//! Neumann boundaries (zero normal gradient), so flow slides along
//! solids instead of entering them.
//!
//! The grid is collocated, so divergence uses backward differences
//! and the pressure gradient forward differences; that pairing makes
//! div(grad(p)) exactly the compact 6-neighbour Laplacian the Jacobi
//! solver inverts (central/central would leave a checkerboard null
//! space and project poorly).
//!
//! Jacobi (rather than Gauss-Seidel) is kept deliberately: every
//! cell of the new iterate reads only the old iterate, so each
//! sweep is slab-parallel with bitwise thread-count-invariant
//! results (see `parallel`). The price is slower convergence per
//! sweep than Gauss-Seidel; the iteration count is the knob.
//! Divergence/pressure buffers are reused scratch.

use crate::grid::{index, velocity_or_zero, FlowGrid};
use crate::math::Vec3;
use crate::parallel::run_slabs;

fn neighbour_p(
    pressure: &[f32],
    obstacle: &[bool],
    dims: [usize; 3],
    x: i32,
    y: i32,
    z: i32,
    own: f32,
) -> f32 {
    if x >= 0
        && y >= 0
        && z >= 0
        && (x as usize) < dims[0]
        && (y as usize) < dims[1]
        && (z as usize) < dims[2]
    {
        let i = index(dims, x as usize, y as usize, z as usize);
        if obstacle[i] {
            own // Neumann: no gradient into the solid.
        } else {
            pressure[i]
        }
    } else {
        own
    }
}

pub(crate) fn project(grid: &mut FlowGrid) {
    let iterations = grid.settings.pressure_iterations;
    if iterations == 0 {
        return;
    }
    let dims = grid.dims;
    let slab = dims[0] * dims[1];
    let h = grid.cell_size;
    let threads = grid.effective_threads();

    // Divergence of the current velocity field.
    let mut divergence = std::mem::take(&mut grid.scratch_divergence);
    {
        let velocity = &grid.velocity;
        let obstacle = &grid.obstacle;
        run_slabs(&mut divergence, dims[2], threads, |z0, chunk| {
            let vel = |x: i32, y: i32, z: i32| {
                velocity_or_zero(velocity, obstacle, dims, x, y, z)
            };
            let base = z0 * slab;
            let mut j = 0;
            for z in z0..z0 + chunk.len() / slab {
                for y in 0..dims[1] {
                    for x in 0..dims[0] {
                        if obstacle[base + j] {
                            chunk[j] = 0.0;
                        } else {
                            let (x, y, z) = (x as i32, y as i32, z as i32);
                            chunk[j] = ((vel(x, y, z).x - vel(x - 1, y, z).x)
                                + (vel(x, y, z).y - vel(x, y - 1, z).y)
                                + (vel(x, y, z).z - vel(x, y, z - 1).z))
                                / h;
                        }
                        j += 1;
                    }
                }
            }
        });
    }

    // Jacobi iterations for laplacian(p) = divergence.
    let mut pressure = std::mem::take(&mut grid.scratch_pressure);
    let mut next = std::mem::take(&mut grid.scratch_pressure_next);
    pressure.fill(0.0);
    {
        let obstacle = &grid.obstacle;
        for _ in 0..iterations {
            run_slabs(&mut next, dims[2], threads, |z0, chunk| {
                let base = z0 * slab;
                let mut j = 0;
                for z in z0..z0 + chunk.len() / slab {
                    for y in 0..dims[1] {
                        for x in 0..dims[0] {
                            let i = base + j;
                            if obstacle[i] {
                                chunk[j] = 0.0;
                            } else {
                                let own = pressure[i];
                                let (x, y, z) = (x as i32, y as i32, z as i32);
                                let sum = neighbour_p(&pressure, obstacle, dims, x + 1, y, z, own)
                                    + neighbour_p(&pressure, obstacle, dims, x - 1, y, z, own)
                                    + neighbour_p(&pressure, obstacle, dims, x, y + 1, z, own)
                                    + neighbour_p(&pressure, obstacle, dims, x, y - 1, z, own)
                                    + neighbour_p(&pressure, obstacle, dims, x, y, z + 1, own)
                                    + neighbour_p(&pressure, obstacle, dims, x, y, z - 1, own);
                                chunk[j] = (sum - divergence[i] * h * h) / 6.0;
                            }
                            j += 1;
                        }
                    }
                }
            });
            std::mem::swap(&mut pressure, &mut next);
        }
    }

    // Subtract the pressure gradient.
    {
        let FlowGrid {
            velocity, obstacle, ..
        } = grid;
        run_slabs(velocity, dims[2], threads, |z0, chunk| {
            let base = z0 * slab;
            let mut j = 0;
            for z in z0..z0 + chunk.len() / slab {
                for y in 0..dims[1] {
                    for x in 0..dims[0] {
                        let i = base + j;
                        if obstacle[i] {
                            chunk[j] = Vec3::ZERO;
                        } else {
                            let own = pressure[i];
                            let (x, y, z) = (x as i32, y as i32, z as i32);
                            let grad = Vec3::new(
                                neighbour_p(&pressure, obstacle, dims, x + 1, y, z, own) - own,
                                neighbour_p(&pressure, obstacle, dims, x, y + 1, z, own) - own,
                                neighbour_p(&pressure, obstacle, dims, x, y, z + 1, own) - own,
                            ) * (1.0 / h);
                            chunk[j] = chunk[j] - grad;
                        }
                        j += 1;
                    }
                }
            }
        });
    }

    grid.scratch_divergence = divergence;
    grid.scratch_pressure = pressure;
    grid.scratch_pressure_next = next;
}

/// Mean absolute divergence over fluid cells (diagnostic / tests).
/// Serial on purpose: a parallel reduction would change the
/// summation order with thread count.
pub fn mean_abs_divergence(grid: &FlowGrid) -> f32 {
    let [nx, ny, nz] = grid.dims;
    let h = grid.cell_size;
    let vel = |x: i32, y: i32, z: i32| -> Vec3 {
        velocity_or_zero(&grid.velocity, &grid.obstacle, grid.dims, x, y, z)
    };
    let mut sum = 0.0f32;
    let mut count = 0usize;
    for z in 0..nz {
        for y in 0..ny {
            for x in 0..nx {
                let i = grid.idx(x, y, z);
                if grid.obstacle[i] {
                    continue;
                }
                let (x, y, z) = (x as i32, y as i32, z as i32);
                let div = ((vel(x, y, z).x - vel(x - 1, y, z).x)
                    + (vel(x, y, z).y - vel(x, y - 1, z).y)
                    + (vel(x, y, z).z - vel(x, y, z - 1).z))
                    / h;
                sum += div.abs();
                count += 1;
            }
        }
    }
    if count > 0 {
        sum / count as f32
    } else {
        0.0
    }
}
