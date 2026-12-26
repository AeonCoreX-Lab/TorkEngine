//! Vegetation regrowth after burning: logistic recovery of health
//! and fuel, faster near healthy neighbours (seed rain), slower in
//! drought. Burned cells return to Unburned once fuel is back.

use crate::fire::{CellState, FireGrid};

#[derive(Clone, Copy, Debug)]
pub struct RegrowthSettings {
    /// Base logistic growth rate per tick.
    pub rate: f32,
    /// Extra growth per healthy neighbour fraction.
    pub seed_rain: f32,
    /// Fuel restored per unit of health gained.
    pub fuel_per_health: f32,
    /// Health at which a Burned cell becomes Unburned again.
    pub recover_threshold: f32,
    /// Moisture restored toward this ambient level per tick.
    pub ambient_moisture: f32,
}

impl Default for RegrowthSettings {
    fn default() -> Self {
        Self {
            rate: 0.02,
            seed_rain: 0.03,
            fuel_per_health: 0.8,
            recover_threshold: 0.35,
            ambient_moisture: 0.2,
        }
    }
}

/// Advance regrowth by `ticks` (fractional allowed). Burning cells
/// do not regrow. Returns how many cells recovered to Unburned.
pub fn regrow(grid: &mut FireGrid, settings: &RegrowthSettings, ticks: f32) -> usize {
    let (w, h) = (grid.width, grid.height);
    // Snapshot health so neighbour bonus is order-independent.
    let health: Vec<f32> = grid.cells.iter().map(|c| c.health).collect();
    let mut recovered = 0usize;
    for z in 0..h {
        for x in 0..w {
            let i = z * w + x;
            if grid.cells[i].state == CellState::Burning {
                continue;
            }
            // Healthy-neighbour fraction.
            let (mut sum, mut count) = (0.0f32, 0.0f32);
            for dz in -1i64..=1 {
                for dx in -1i64..=1 {
                    if dx == 0 && dz == 0 {
                        continue;
                    }
                    let (nx, nz) = (x as i64 + dx, z as i64 + dz);
                    if nx < 0 || nz < 0 || nx >= w as i64 || nz >= h as i64 {
                        continue;
                    }
                    sum += health[nz as usize * w + nx as usize];
                    count += 1.0;
                }
            }
            let neighbour = if count > 0.0 { sum / count } else { 0.0 };
            let c = &mut grid.cells[i];
            // Logistic: slow at 0 (needs seed rain) and near 1.
            let seed = 0.05 + settings.seed_rain * neighbour;
            let growth = (settings.rate * c.health * (1.0 - c.health)
                + seed * (1.0 - c.health))
                * ticks;
            let before = c.health;
            c.health = (c.health + growth).clamp(0.0, 1.0);
            let gained = c.health - before;
            c.fuel = (c.fuel + gained * settings.fuel_per_health).clamp(0.0, 1.0);
            // Moisture relaxes back to ambient.
            c.moisture += (settings.ambient_moisture - c.moisture) * (0.05 * ticks).min(1.0);
            if c.state == CellState::Burned && c.health >= settings.recover_threshold {
                c.state = CellState::Unburned;
                recovered += 1;
            }
        }
    }
    recovered
}
