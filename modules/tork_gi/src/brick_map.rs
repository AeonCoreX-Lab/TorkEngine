//! Shared sparse-brick addressing for the two Brixelizer GI
//! cache levels (radiance cache and SH irradiance cache).
//!
//! Both caches live on exactly the allocated bricks of a
//! [`BrickGrid`] — empty space allocates nothing in either
//! level, which is the sparsity the Brixelizer structure exists
//! for. This type owns the geometry (origin, voxel size, brick
//! dimensions) and the deterministic coordinate -> slot mapping
//! (sorted coordinate order, the same order `pack_brick_grid`
//! packs the GPU atlas in), so a cache slot, an atlas slot and
//! a GPU buffer record for one brick always agree.

use crate::brick::{BrickGrid, BRICK_EDGE};
use crate::math::Vec3;
use std::collections::BTreeMap;

/// Geometry + sparse slot mapping shared by both cache levels.
#[derive(Clone, Debug, PartialEq)]
pub struct BrickMap {
    origin: Vec3,
    voxel_size: f32,
    brick_dims: [usize; 3],
    /// Allocated brick coordinates in slot order (sorted).
    coords: Vec<[i32; 3]>,
    slots: BTreeMap<[i32; 3], usize>,
}

impl BrickMap {
    /// Map over the allocated bricks of a baked grid.
    pub fn from_grid(grid: &BrickGrid) -> Self {
        let coords: Vec<[i32; 3]> = grid.bricks().map(|(coord, _)| coord).collect();
        Self::from_coords(grid.origin(), grid.voxel_size(), grid.brick_dims(), &coords)
    }

    /// Map over an explicit candidate-brick list (the GPU path
    /// allocates candidate bricks before voxelisation, so its
    /// caches are built from the same list). Out-of-range and
    /// duplicate coordinates are dropped; order is sorted so
    /// slot assignment is deterministic regardless of input
    /// order.
    pub fn from_coords(
        origin: Vec3,
        voxel_size: f32,
        brick_dims: [usize; 3],
        coords: &[[i32; 3]],
    ) -> Self {
        let mut sorted: Vec<[i32; 3]> = coords
            .iter()
            .copied()
            .filter(|c| {
                c[0] >= 0
                    && c[1] >= 0
                    && c[2] >= 0
                    && (c[0] as usize) < brick_dims[0]
                    && (c[1] as usize) < brick_dims[1]
                    && (c[2] as usize) < brick_dims[2]
            })
            .collect();
        // Canonical slot order is lexicographic (x, then y, then
        // z): the order BrickGrid::bricks iterates and
        // pack_brick_grid packs the atlas in. The GPU harness
        // sorts its candidate bricks the same way, so a cache
        // slot, an atlas slot and a GPU record index agree.
        sorted.sort();
        sorted.dedup();
        let slots = sorted
            .iter()
            .enumerate()
            .map(|(slot, coord)| (*coord, slot))
            .collect();
        Self {
            origin,
            voxel_size: voxel_size.max(1e-6),
            brick_dims,
            coords: sorted,
            slots,
        }
    }

    pub fn origin(&self) -> Vec3 {
        self.origin
    }
    pub fn voxel_size(&self) -> f32 {
        self.voxel_size
    }
    pub fn brick_dims(&self) -> [usize; 3] {
        self.brick_dims
    }
    /// World-space edge length of one brick.
    pub fn brick_world(&self) -> f32 {
        self.voxel_size * BRICK_EDGE as f32
    }
    pub fn allocated_bricks(&self) -> usize {
        self.coords.len()
    }
    pub fn total_bricks(&self) -> usize {
        self.brick_dims[0] * self.brick_dims[1] * self.brick_dims[2]
    }
    /// Allocated coordinates in slot order.
    pub fn coords(&self) -> &[[i32; 3]] {
        &self.coords
    }
    pub fn slot_of(&self, coord: [i32; 3]) -> Option<usize> {
        self.slots.get(&coord).copied()
    }
    pub fn coord_of(&self, slot: usize) -> Option<[i32; 3]> {
        self.coords.get(slot).copied()
    }

    /// Brick coordinate containing a world point, whether or not
    /// that brick is allocated. `None` outside the grid.
    pub fn brick_coord_of(&self, point: Vec3) -> Option<[i32; 3]> {
        if !(point.x.is_finite() && point.y.is_finite() && point.z.is_finite()) {
            return None;
        }
        let g = (point - self.origin) * (1.0 / self.brick_world());
        let coord = [g.x.floor() as i32, g.y.floor() as i32, g.z.floor() as i32];
        if coord[0] < 0
            || coord[1] < 0
            || coord[2] < 0
            || coord[0] as usize >= self.brick_dims[0]
            || coord[1] as usize >= self.brick_dims[1]
            || coord[2] as usize >= self.brick_dims[2]
        {
            None
        } else {
            Some(coord)
        }
    }

    /// Slot of the allocated brick containing a point, if any.
    pub fn slot_at(&self, point: Vec3) -> Option<usize> {
        self.slot_of(self.brick_coord_of(point)?)
    }

    /// World-space centre of a brick coordinate.
    pub fn brick_center(&self, coord: [i32; 3]) -> Vec3 {
        self.origin
            + Vec3::new(
                coord[0] as f32 + 0.5,
                coord[1] as f32 + 0.5,
                coord[2] as f32 + 0.5,
            ) * self.brick_world()
    }

    /// The six face-neighbour coordinates of a brick.
    pub fn neighbours(coord: [i32; 3]) -> [[i32; 3]; 6] {
        [
            [coord[0] - 1, coord[1], coord[2]],
            [coord[0] + 1, coord[1], coord[2]],
            [coord[0], coord[1] - 1, coord[2]],
            [coord[0], coord[1] + 1, coord[2]],
            [coord[0], coord[1], coord[2] - 1],
            [coord[0], coord[1], coord[2] + 1],
        ]
    }
}
