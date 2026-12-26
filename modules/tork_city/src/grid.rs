//! Deterministic procedural city grid: blocks separated by roads,
//! each block assigned a land use and filled with building
//! footprints/heights from the seed. Same seed + config always
//! produces the identical city (per-cell RNG streams, so block
//! generation order is irrelevant).

use crate::geom::{clamp, Rng, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LandUse {
    Residential,
    Commercial,
    Office,
    Park,
    Plaza,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Building {
    /// Footprint centre, world XZ.
    pub center: Vec2,
    /// Footprint size (x, z) in metres.
    pub size: Vec2,
    pub height: f32,
    pub floors: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub ix: i32,
    pub iz: i32,
    pub center: Vec2,
    pub land_use: LandUse,
    pub buildings: Vec<Building>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CityConfig {
    pub blocks_x: u32,
    pub blocks_z: u32,
    /// Block edge length in metres (square blocks).
    pub block_size: f32,
    pub road_width: f32,
    pub seed: u64,
    /// Buildings taller near the centre: height multiplier at the
    /// centre vs. the edge.
    pub centre_height_boost: f32,
}
impl Default for CityConfig {
    fn default() -> Self {
        Self {
            blocks_x: 8,
            blocks_z: 8,
            block_size: 60.0,
            road_width: 14.0,
            seed: 1,
            centre_height_boost: 3.0,
        }
    }
}
impl CityConfig {
    pub fn pitch(&self) -> f32 {
        clamp(self.block_size, 10.0, 500.0) + clamp(self.road_width, 4.0, 100.0)
    }
    pub fn block_center(&self, ix: i32, iz: i32) -> Vec2 {
        Vec2::new(ix as f32 * self.pitch(), iz as f32 * self.pitch())
    }
    /// Intersection (road crossing) centres: a `(blocks+1)^2` grid
    /// offset half a pitch from block centres.
    pub fn intersection(&self, ix: i32, iz: i32) -> Vec2 {
        Vec2::new(
            ix as f32 * self.pitch() - self.pitch() * 0.5,
            iz as f32 * self.pitch() - self.pitch() * 0.5,
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct City {
    pub config: CityConfig,
    pub blocks: Vec<Block>,
}

pub fn generate_city(config: CityConfig) -> City {
    let mut blocks = Vec::new();
    let cx = (config.blocks_x as f32 - 1.0) * 0.5;
    let cz = (config.blocks_z as f32 - 1.0) * 0.5;
    let max_dist = (cx * cx + cz * cz).sqrt().max(1.0);
    for iz in 0..config.blocks_z as i32 {
        for ix in 0..config.blocks_x as i32 {
            let mut rng = Rng::for_cell(config.seed, ix, iz);
            let centre_factor = 1.0 - ((ix as f32 - cx).powi(2) + (iz as f32 - cz).powi(2)).sqrt() / max_dist;
            let land_use = pick_land_use(&mut rng, centre_factor);
            let center = config.block_center(ix, iz);
            let buildings = fill_block(&config, &mut rng, center, land_use, centre_factor);
            blocks.push(Block { ix, iz, center, land_use, buildings });
        }
    }
    City { config, blocks }
}

fn pick_land_use(rng: &mut Rng, centre_factor: f32) -> LandUse {
    let roll = rng.next_f32();
    // Parks/plazas anywhere; office/commercial concentrate centrally.
    if roll < 0.08 {
        LandUse::Park
    } else if roll < 0.12 {
        LandUse::Plaza
    } else if roll < 0.12 + 0.45 * centre_factor {
        LandUse::Office
    } else if roll < 0.12 + 0.45 * centre_factor + 0.25 {
        LandUse::Commercial
    } else {
        LandUse::Residential
    }
}

fn fill_block(
    config: &CityConfig,
    rng: &mut Rng,
    center: Vec2,
    land_use: LandUse,
    centre_factor: f32,
) -> Vec<Building> {
    if matches!(land_use, LandUse::Park | LandUse::Plaza) {
        return Vec::new();
    }
    // Subdivide the block into a 2x2 or 3x3 lot grid with jitter.
    let lots = if rng.next_f32() < 0.5 { 2 } else { 3 };
    let usable = clamp(config.block_size, 10.0, 500.0) * 0.92;
    let lot = usable / lots as f32;
    let boost = 1.0 + (config.centre_height_boost.max(1.0) - 1.0) * centre_factor;
    let (min_h, max_h) = match land_use {
        LandUse::Residential => (6.0, 24.0),
        LandUse::Commercial => (8.0, 30.0),
        LandUse::Office => (20.0, 60.0),
        _ => (0.0, 0.0),
    };
    let mut out = Vec::new();
    for lz in 0..lots {
        for lx in 0..lots {
            if rng.next_f32() < 0.12 {
                continue; // occasional empty lot / courtyard
            }
            let offset = Vec2::new(
                -usable * 0.5 + lot * (lx as f32 + 0.5) + rng.range_f32(-2.0, 2.0),
                -usable * 0.5 + lot * (lz as f32 + 0.5) + rng.range_f32(-2.0, 2.0),
            );
            let size = Vec2::new(
                lot * rng.range_f32(0.55, 0.85),
                lot * rng.range_f32(0.55, 0.85),
            );
            let height = rng.range_f32(min_h, max_h) * boost;
            out.push(Building {
                center: center.add(offset),
                size,
                height,
                floors: (height / 3.2).floor().max(1.0) as u32,
            });
        }
    }
    out
}

impl City {
    pub fn building_count(&self) -> usize {
        self.blocks.iter().map(|b| b.buildings.len()).sum()
    }
    pub fn max_height(&self) -> f32 {
        self.blocks
            .iter()
            .flat_map(|b| b.buildings.iter())
            .map(|b| b.height)
            .fold(0.0, f32::max)
    }
    pub fn block_at(&self, ix: i32, iz: i32) -> Option<&Block> {
        self.blocks.iter().find(|b| b.ix == ix && b.iz == iz)
    }
}
