//! One navmesh tile: the built (queryable) walkability for a
//! `tile_size × tile_size` block of cells. Tiles are rebuilt only
//! when an obstacle or base-geometry change dirties them — the
//! TileCache idea from Detour, reimplemented on a grid.

#[derive(Clone, Debug)]
pub(crate) struct Tile {
    /// Row-major walkability, `width × height` (edge tiles clip).
    pub walkable: Vec<bool>,
    pub width: usize,
    pub height: usize,
    pub rebuild_count: u64,
}

impl Tile {
    pub(crate) fn new(width: usize, height: usize) -> Self {
        Tile {
            walkable: vec![true; width * height],
            width,
            height,
            rebuild_count: 0,
        }
    }
    pub(crate) fn get(&self, local_x: usize, local_y: usize) -> bool {
        self.walkable[local_y * self.width + local_x]
    }
}
