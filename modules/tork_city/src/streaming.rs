//! Vertical (Y) streaming cell selection. Cities are tall: a
//! player in a penthouse does not need the basement, and a player
//! in a subway does not need the rooftops. Cells are addressed
//! `(x, y_layer, z)` and selected in a horizontal radius plus a
//! vertical layer window around the focus, prioritised by
//! distance so the loader can budget loads per frame.

use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CellCoord {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StreamingConfig {
    /// Horizontal cell edge, metres.
    pub cell_size: f32,
    /// Vertical layer height, metres (e.g. ~4 floors).
    pub layer_height: f32,
    /// Horizontal radius in cells (Chebyshev ring).
    pub radius_cells: i32,
    pub layers_below: i32,
    pub layers_above: i32,
}
impl Default for StreamingConfig {
    fn default() -> Self {
        Self {
            cell_size: 74.0, // one default city pitch
            layer_height: 12.0,
            radius_cells: 2,
            layers_below: 1,
            layers_above: 2,
        }
    }
}

impl StreamingConfig {
    pub fn cell_of(&self, x: f32, y: f32, z: f32) -> CellCoord {
        let cs = self.cell_size.max(1.0);
        let lh = self.layer_height.max(1.0);
        CellCoord {
            x: (crate::geom::finite(x) / cs).floor() as i32,
            y: (crate::geom::finite(y) / lh).floor() as i32,
            z: (crate::geom::finite(z) / cs).floor() as i32,
        }
    }

    /// Desired cell set around a focus position, sorted by
    /// priority: horizontal ring first, then vertical distance,
    /// so ground-level neighbours load before distant rooftops.
    pub fn select_cells(&self, focus_x: f32, focus_y: f32, focus_z: f32) -> Vec<CellCoord> {
        let centre = self.cell_of(focus_x, focus_y, focus_z);
        let r = self.radius_cells.clamp(0, 16);
        let below = self.layers_below.clamp(0, 32);
        let above = self.layers_above.clamp(0, 32);
        let mut cells = Vec::new();
        for dz in -r..=r {
            for dx in -r..=r {
                for dy in -below..=above {
                    cells.push(CellCoord {
                        x: centre.x + dx,
                        y: centre.y + dy,
                        z: centre.z + dz,
                    });
                }
            }
        }
        cells.sort_by_key(|c| {
            let ring = (c.x - centre.x).abs().max((c.z - centre.z).abs());
            let vertical = (c.y - centre.y).abs();
            // Weighted distance: a layer step costs as much as two
            // horizontal rings, so same-layer neighbours load
            // before the cell directly overhead/underfoot.
            (ring + 2 * vertical, vertical, ring, c.y, c.x, c.z)
        });
        cells
    }
}

/// Diff a currently-loaded set against the desired set.
/// Returns `(to_load_in_priority_order, to_unload_sorted)`.
pub fn streaming_diff(
    loaded: &BTreeSet<CellCoord>,
    desired_in_priority_order: &[CellCoord],
) -> (Vec<CellCoord>, Vec<CellCoord>) {
    let desired: BTreeSet<CellCoord> = desired_in_priority_order.iter().copied().collect();
    let to_load: Vec<CellCoord> = desired_in_priority_order
        .iter()
        .copied()
        .filter(|c| !loaded.contains(c))
        .collect();
    let to_unload: Vec<CellCoord> =
        loaded.iter().copied().filter(|c| !desired.contains(c)).collect();
    (to_load, to_unload)
}
