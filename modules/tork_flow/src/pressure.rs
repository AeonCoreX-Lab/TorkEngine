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

use crate::grid::FlowGrid;
use crate::math::Vec3;

pub(crate) fn project(grid: &mut FlowGrid) {
    let iterations = grid.settings.pressure_iterations;
    if iterations == 0 {
        return;
    }
    let [nx, ny, nz] = grid.dims;
    let h = grid.cell_size;
    let n = nx * ny * nz;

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

    // Divergence of the current velocity field.
    let mut divergence = vec![0.0f32; n];
    for z in 0..nz {
        for y in 0..ny {
            for x in 0..nx {
                let i = grid.idx(x, y, z);
                if grid.obstacle[i] {
                    continue;
                }
                let (x, y, z) = (x as i32, y as i32, z as i32);
                divergence[i] = ((vel(grid, x, y, z).x - vel(grid, x - 1, y, z).x)
                    + (vel(grid, x, y, z).y - vel(grid, x, y - 1, z).y)
                    + (vel(grid, x, y, z).z - vel(grid, x, y, z - 1).z))
                    / h;
            }
        }
    }

    // Jacobi iterations for laplacian(p) = divergence.
    let mut pressure = vec![0.0f32; n];
    let mut next = vec![0.0f32; n];
    let neighbour_p = |pressure: &[f32], grid: &FlowGrid, x: i32, y: i32, z: i32, own: f32| -> f32 {
        if grid.in_bounds(x, y, z) {
            let i = grid.idx(x as usize, y as usize, z as usize);
            if grid.obstacle[i] {
                own // Neumann: no gradient into the solid.
            } else {
                pressure[i]
            }
        } else {
            own
        }
    };
    for _ in 0..iterations {
        for z in 0..nz {
            for y in 0..ny {
                for x in 0..nx {
                    let i = grid.idx(x, y, z);
                    if grid.obstacle[i] {
                        next[i] = 0.0;
                        continue;
                    }
                    let own = pressure[i];
                    let (x, y, z) = (x as i32, y as i32, z as i32);
                    let sum = neighbour_p(&pressure, grid, x + 1, y, z, own)
                        + neighbour_p(&pressure, grid, x - 1, y, z, own)
                        + neighbour_p(&pressure, grid, x, y + 1, z, own)
                        + neighbour_p(&pressure, grid, x, y - 1, z, own)
                        + neighbour_p(&pressure, grid, x, y, z + 1, own)
                        + neighbour_p(&pressure, grid, x, y, z - 1, own);
                    next[i] = (sum - divergence[i] * h * h) / 6.0;
                }
            }
        }
        std::mem::swap(&mut pressure, &mut next);
    }

    // Subtract the pressure gradient.
    for z in 0..nz {
        for y in 0..ny {
            for x in 0..nx {
                let i = grid.idx(x, y, z);
                if grid.obstacle[i] {
                    grid.velocity[i] = Vec3::ZERO;
                    continue;
                }
                let own = pressure[i];
                let (x, y, z) = (x as i32, y as i32, z as i32);
                let grad = Vec3::new(
                    neighbour_p(&pressure, grid, x + 1, y, z, own) - own,
                    neighbour_p(&pressure, grid, x, y + 1, z, own) - own,
                    neighbour_p(&pressure, grid, x, y, z + 1, own) - own,
                ) * (1.0 / h);
                grid.velocity[i] = grid.velocity[i] - grad;
            }
        }
    }
}

/// Mean absolute divergence over fluid cells (diagnostic / tests).
pub fn mean_abs_divergence(grid: &FlowGrid) -> f32 {
    let [nx, ny, nz] = grid.dims;
    let h = grid.cell_size;
    let vel = |x: i32, y: i32, z: i32| -> Vec3 {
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
