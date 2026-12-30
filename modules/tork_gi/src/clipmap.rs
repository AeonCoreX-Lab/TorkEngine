//! Toroidal clipmap GI — the large-world path, after the published
//! daGI design (Gaijin, GDC 2019 "Scalable Real-Time Global
//! Illumination for Large Scenes", written summary on enlisted.net;
//! Dagor Engine is BSD-3-Clause, see docs/dagi-study.md). Ideas
//! reimplemented in this module's own structure; no Dagor code was
//! copied or ported.
//!
//! How it differs from the radiance-cascade solver in this crate:
//! cascades solve a bounded volume exactly per update, while this
//! path is built for unbounded worlds around a moving camera:
//!
//! - **Nested toroidal clipmaps.** Several 3D grids centred on the
//!   camera, each level doubling cell size and world extent at the
//!   same texel count. Storage is addressed toroidally (wrap), so
//!   camera movement copies nothing: only the slab of cells that
//!   newly enters each level is filled in, initialised from the
//!   coarser level so light does not leak through fresh cells.
//! - **Lit scene voxels fed back from shading.** The scene
//!   representation stores already-lit radiance + opacity, injected
//!   from shaded surface samples (the G-buffer feedback step on
//!   GPU). Because injected radiance already includes the previous
//!   irradiance field, iterating inject/update gives multi-bounce
//!   transport with no extra pass. Semi-transparent opacity models
//!   foliage/ajure geometry instead of over-darkening it.
//! - **Ambient-cube irradiance cells**, ray-cast against the scene
//!   clipmap (brute-force voxel traversal, no cone approximation,
//!   so thin geometry is not skipped), sky radiance on a miss.
//! - **Budgeted stochastic refresh.** Each update relights only a
//!   budgeted subset of cells, prioritising never-updated cells
//!   that intersect geometry, then oldest cells with an
//!   age-weighted hash jitter — convergence cost is a knob, not a
//!   function of world size.
//! - **Invalidation** of scene voxels in a changed region
//!   (destruction / construction), refilled by later injection.
//!
//! Honest status: CPU reference. The GPU mapping is direct
//! (volume textures with wrap addressing, compute dispatch over
//! the refresh queue, G-buffer injection), but no RenderingDevice
//! pass consumes this yet; that wiring is queued, not claimed.

use crate::ambient_cube::{AmbientCube, FACE_AXES};
use crate::math::Vec3;

#[derive(Clone, Copy, Debug)]
pub struct ClipmapSettings {
    /// Nested levels; level l has cell size `finest_cell * 2^l`.
    pub levels: usize,
    /// Cells per axis in every level (same texel count per level).
    pub cells: usize,
    /// World size of a level-0 cell, metres.
    pub finest_cell: f32,
    /// Fibonacci-sphere rays cast per refreshed cell.
    pub rays_per_cell: usize,
    /// Exponential averaging weight for scene-voxel injection.
    pub inject_alpha: f32,
}

impl Default for ClipmapSettings {
    fn default() -> Self {
        Self {
            levels: 3,
            cells: 16,
            finest_cell: 1.0,
            rays_per_cell: 64,
            inject_alpha: 0.35,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct SceneVoxel {
    radiance: Vec3,
    opacity: f32,
    valid: bool,
}

#[derive(Clone, Debug)]
struct Level {
    cell_size: f32,
    /// World cell coordinate of the level's minimum corner.
    origin: [i64; 3],
    scene: Vec<SceneVoxel>,
    irradiance: Vec<AmbientCube>,
    /// Frames since refresh; u32::MAX = never updated.
    age: Vec<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ClipmapStats {
    pub cells_filled: usize,
    pub cells_refreshed: usize,
    pub scene_voxels_valid: usize,
}

pub struct ClipmapGi {
    settings: ClipmapSettings,
    levels: Vec<Level>,
    frame: u64,
    pub sky: Vec3,
}

fn hash01(a: u64, b: u64) -> f32 {
    let mut h = a.wrapping_mul(0x9E3779B97F4A7C15) ^ b.wrapping_mul(0xC2B2AE3D27D4EB4F);
    h ^= h >> 29;
    h = h.wrapping_mul(0xBF58476D1CE4E5B9);
    h ^= h >> 32;
    (h >> 40) as f32 / (1u64 << 24) as f32
}

/// Deterministic Fibonacci-sphere direction i of n.
fn fib_dir(i: usize, n: usize) -> Vec3 {
    let t = (i as f32 + 0.5) / n as f32;
    let y = 1.0 - 2.0 * t;
    let r = (1.0 - y * y).max(0.0).sqrt();
    let phi = i as f32 * 2.399_963_2; // golden angle
    Vec3::new(r * phi.cos(), y, r * phi.sin())
}

impl ClipmapGi {
    pub fn new(settings: ClipmapSettings, sky: Vec3) -> Self {
        let n = settings.cells.pow(3);
        let levels = (0..settings.levels)
            .map(|l| Level {
                cell_size: settings.finest_cell * (1usize << l) as f32,
                origin: [i64::MIN / 4; 3],
                scene: vec![SceneVoxel::default(); n],
                irradiance: vec![AmbientCube::ZERO; n],
                age: vec![u32::MAX; n],
            })
            .collect();
        Self { settings, levels, frame: 0, sky }
    }

    pub fn settings(&self) -> ClipmapSettings {
        self.settings
    }

    /// World extent (metres) covered by the coarsest level.
    pub fn world_extent(&self) -> f32 {
        self.settings.finest_cell
            * (1usize << (self.settings.levels - 1)) as f32
            * self.settings.cells as f32
    }

    /// Bytes for scene + irradiance + age storage, all levels.
    pub fn memory_bytes(&self) -> usize {
        let per_cell = std::mem::size_of::<SceneVoxel>()
            + std::mem::size_of::<AmbientCube>()
            + std::mem::size_of::<u32>();
        per_cell * self.settings.cells.pow(3) * self.settings.levels
    }

    fn index(&self, cell: [i64; 3]) -> usize {
        let c = self.settings.cells as i64;
        let x = cell[0].rem_euclid(c) as usize;
        let y = cell[1].rem_euclid(c) as usize;
        let z = cell[2].rem_euclid(c) as usize;
        (z * self.settings.cells + y) * self.settings.cells + x
    }

    fn cell_of(level: &Level, pos: Vec3) -> [i64; 3] {
        [
            (pos.x / level.cell_size).floor() as i64,
            (pos.y / level.cell_size).floor() as i64,
            (pos.z / level.cell_size).floor() as i64,
        ]
    }

    fn contains(&self, level: &Level, cell: [i64; 3]) -> bool {
        let c = self.settings.cells as i64;
        (0..3).all(|a| cell[a] >= level.origin[a] && cell[a] < level.origin[a] + c)
    }

    fn cell_center(level: &Level, cell: [i64; 3]) -> Vec3 {
        Vec3::new(
            (cell[0] as f32 + 0.5) * level.cell_size,
            (cell[1] as f32 + 0.5) * level.cell_size,
            (cell[2] as f32 + 0.5) * level.cell_size,
        )
    }

    /// Recentre every level on the camera (snapped to its cell
    /// grid). Toroidal storage means surviving cells are untouched;
    /// only entering cells are filled — scene/irradiance initialised
    /// from the coarser level when available so fresh cells neither
    /// leak light nor start black. Returns cells filled.
    pub fn move_to(&mut self, camera: Vec3) -> usize {
        let cells = self.settings.cells as i64;
        let mut filled = 0usize;
        for l in 0..self.levels.len() {
            let cs = self.levels[l].cell_size;
            let centre = [
                (camera.x / cs).floor() as i64,
                (camera.y / cs).floor() as i64,
                (camera.z / cs).floor() as i64,
            ];
            let new_origin = [
                centre[0] - cells / 2,
                centre[1] - cells / 2,
                centre[2] - cells / 2,
            ];
            if new_origin == self.levels[l].origin {
                continue;
            }
            let old_origin = self.levels[l].origin;
            // Collect entering cells first (borrow discipline).
            let mut entering: Vec<[i64; 3]> = Vec::new();
            for z in 0..cells {
                for y in 0..cells {
                    for x in 0..cells {
                        let cell = [new_origin[0] + x, new_origin[1] + y, new_origin[2] + z];
                        let was_inside = (0..3)
                            .all(|a| cell[a] >= old_origin[a] && cell[a] < old_origin[a] + cells);
                        if !was_inside {
                            entering.push(cell);
                        }
                    }
                }
            }
            self.levels[l].origin = new_origin;
            for cell in entering {
                let idx = self.index(cell);
                let pos = Self::cell_center(&self.levels[l], cell);
                // Fill from coarser neighbour level if it has data.
                let (scene, cube) = if l + 1 < self.levels.len() {
                    let coarse = &self.levels[l + 1];
                    let ccell = Self::cell_of(coarse, pos);
                    if self.contains(coarse, ccell) {
                        let cidx = self.index(ccell);
                        (coarse.scene[cidx], coarse.irradiance[cidx])
                    } else {
                        (SceneVoxel::default(), AmbientCube::constant(self.sky))
                    }
                } else {
                    (SceneVoxel::default(), AmbientCube::constant(self.sky))
                };
                self.levels[l].scene[idx] = scene;
                self.levels[l].irradiance[idx] = cube;
                self.levels[l].age[idx] = u32::MAX;
                filled += 1;
            }
        }
        filled
    }

    /// Inject one shaded surface sample (the G-buffer feedback
    /// step): `lit_radiance` is outgoing radiance after direct +
    /// current indirect lighting, which is what makes iteration
    /// multi-bounce. `opacity` < 1 models foliage. Every level
    /// containing the point is updated, exponentially averaged.
    pub fn inject_surface(&mut self, pos: Vec3, lit_radiance: Vec3, opacity: f32) {
        let alpha = self.settings.inject_alpha.clamp(0.0, 1.0);
        for l in 0..self.levels.len() {
            let cell = Self::cell_of(&self.levels[l], pos);
            if !self.contains(&self.levels[l], cell) {
                continue;
            }
            let idx = self.index(cell);
            let v = &mut self.levels[l].scene[idx];
            if v.valid {
                v.radiance = v.radiance * (1.0 - alpha) + lit_radiance * alpha;
                v.opacity = (v.opacity * (1.0 - alpha) + opacity * alpha).clamp(0.0, 1.0);
            } else {
                v.radiance = lit_radiance;
                v.opacity = opacity.clamp(0.0, 1.0);
                v.valid = true;
            }
        }
    }

    /// Clear scene voxels in a world-space box (destruction /
    /// construction changed the geometry there).
    pub fn invalidate_box(&mut self, min: Vec3, max: Vec3) -> usize {
        let mut cleared = 0usize;
        for l in 0..self.levels.len() {
            let lo = Self::cell_of(&self.levels[l], min);
            let hi = Self::cell_of(&self.levels[l], max);
            for z in lo[2]..=hi[2] {
                for y in lo[1]..=hi[1] {
                    for x in lo[0]..=hi[0] {
                        let cell = [x, y, z];
                        if self.contains(&self.levels[l], cell) {
                            let idx = self.index(cell);
                            if self.levels[l].scene[idx].valid {
                                cleared += 1;
                            }
                            self.levels[l].scene[idx] = SceneVoxel::default();
                            self.levels[l].age[idx] = u32::MAX;
                        }
                    }
                }
            }
        }
        cleared
    }

    /// Ray-march the scene clipmap at `level`: accumulate-and-
    /// extinct through semi-transparent voxels, stop at opaque,
    /// sky on a miss. Brute-force traversal — thin geometry is
    /// hit, not cone-skipped.
    fn trace(&self, level: usize, origin: Vec3, dir: Vec3, max_dist: f32) -> Vec3 {
        let lv = &self.levels[level];
        let step = lv.cell_size * 0.5;
        let mut transmittance = 1.0f32;
        let mut gathered = Vec3::ZERO;
        let mut t = step;
        while t < max_dist && transmittance > 0.01 {
            let pos = origin + dir * t;
            let cell = Self::cell_of(lv, pos);
            if !self.contains(lv, cell) {
                break;
            }
            let v = lv.scene[self.index(cell)];
            if v.valid && v.opacity > 0.0 {
                if v.opacity >= 0.99 {
                    gathered = gathered + v.radiance * transmittance;
                    return gathered;
                }
                gathered = gathered + v.radiance * (transmittance * v.opacity);
                transmittance *= 1.0 - v.opacity;
            }
            t += step;
        }
        gathered + self.sky * transmittance
    }

    /// Relight up to `budget` irradiance cells: never-updated
    /// geometry-intersecting cells first, then oldest cells with
    /// age-weighted hash jitter. Temporal exponential blend with
    /// weight growing in cell age, so stale cells converge fast
    /// and fresh cells stay stable.
    pub fn update(&mut self, budget: usize) -> ClipmapStats {
        self.frame += 1;
        for lv in &mut self.levels {
            for a in &mut lv.age {
                if *a != u32::MAX {
                    *a = a.saturating_add(1);
                }
            }
        }
        // Candidate queue: (priority, level, cell). Higher first.
        let cells = self.settings.cells as i64;
        let mut queue: Vec<(f32, usize, [i64; 3])> = Vec::new();
        for (l, lv) in self.levels.iter().enumerate() {
            for z in 0..cells {
                for y in 0..cells {
                    for x in 0..cells {
                        let cell = [lv.origin[0] + x, lv.origin[1] + y, lv.origin[2] + z];
                        let idx = self.index(cell);
                        let age = lv.age[idx];
                        let jitter = hash01(self.frame, (l as u64) << 56 | idx as u64);
                        let priority = if age == u32::MAX {
                            // Never updated: geometry cells first.
                            if lv.scene[idx].valid { 1.0e9 + jitter } else { 1.0e8 + jitter }
                        } else {
                            age as f32 * (0.25 + jitter)
                        };
                        queue.push((priority, l, cell));
                    }
                }
            }
        }
        queue.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        queue.truncate(budget);

        let rays = self.settings.rays_per_cell.max(6);
        let mut refreshed = 0usize;
        for (_, l, cell) in queue {
            let centre = Self::cell_center(&self.levels[l], cell);
            let max_dist = self.levels[l].cell_size * self.settings.cells as f32 * 0.5;
            let mut face_sum = [Vec3::ZERO; 6];
            let mut face_w = [0.0f32; 6];
            for r in 0..rays {
                let dir = fib_dir(r, rays);
                let radiance = self.trace(l, centre, dir, max_dist);
                for f in 0..6 {
                    let w = dir.dot(FACE_AXES[f]).max(0.0);
                    face_sum[f] = face_sum[f] + radiance * w;
                    face_w[f] += w;
                }
            }
            let mut cube = AmbientCube::ZERO;
            for f in 0..6 {
                if face_w[f] > 1e-6 {
                    cube.faces[f] = face_sum[f] * (1.0 / face_w[f]);
                }
            }
            let idx = self.index(cell);
            let age = self.levels[l].age[idx];
            let alpha = if age == u32::MAX {
                1.0
            } else {
                (0.15 + 0.05 * age as f32).min(0.85)
            };
            self.levels[l].irradiance[idx] =
                self.levels[l].irradiance[idx].lerp(cube, alpha);
            self.levels[l].age[idx] = 0;
            refreshed += 1;
        }
        ClipmapStats {
            cells_filled: 0,
            cells_refreshed: refreshed,
            scene_voxels_valid: self
                .levels
                .iter()
                .flat_map(|lv| lv.scene.iter())
                .filter(|v| v.valid)
                .count(),
        }
    }

    fn sample_level(&self, level: usize, pos: Vec3, normal: Vec3) -> Option<Vec3> {
        let lv = &self.levels[level];
        let cell = Self::cell_of(lv, pos);
        if !self.contains(lv, cell) {
            return None;
        }
        // Trilinear over the 8 surrounding cell centres.
        let local = Vec3::new(
            pos.x / lv.cell_size - 0.5,
            pos.y / lv.cell_size - 0.5,
            pos.z / lv.cell_size - 0.5,
        );
        let base = [local.x.floor() as i64, local.y.floor() as i64, local.z.floor() as i64];
        let frac = [local.x - base[0] as f32, local.y - base[1] as f32, local.z - base[2] as f32];
        let mut acc = Vec3::ZERO;
        let mut wsum = 0.0f32;
        for dz in 0..2i64 {
            for dy in 0..2i64 {
                for dx in 0..2i64 {
                    let c = [base[0] + dx, base[1] + dy, base[2] + dz];
                    if !self.contains(lv, c) {
                        continue;
                    }
                    let w = (if dx == 0 { 1.0 - frac[0] } else { frac[0] })
                        * (if dy == 0 { 1.0 - frac[1] } else { frac[1] })
                        * (if dz == 0 { 1.0 - frac[2] } else { frac[2] });
                    acc = acc + lv.irradiance[self.index(c)].sample(normal) * w;
                    wsum += w;
                }
            }
        }
        if wsum > 1e-6 {
            Some(acc * (1.0 / wsum))
        } else {
            None
        }
    }

    /// Indirect + sky irradiance at a point: finest containing
    /// level, blended toward the coarser level near its border so
    /// cascade seams do not show. Outside every level: sky.
    pub fn sample_irradiance(&self, pos: Vec3, normal: Vec3) -> Vec3 {
        for l in 0..self.levels.len() {
            let lv = &self.levels[l];
            let cell = Self::cell_of(lv, pos);
            if !self.contains(lv, cell) {
                continue;
            }
            let fine = match self.sample_level(l, pos, normal) {
                Some(v) => v,
                None => continue,
            };
            if l + 1 >= self.levels.len() {
                return fine;
            }
            // Border distance in cells -> seam blend factor.
            let cells = self.settings.cells as i64;
            let edge = (0..3)
                .map(|a| (cell[a] - lv.origin[a]).min(lv.origin[a] + cells - 1 - cell[a]))
                .min()
                .unwrap_or(0);
            if edge >= 2 {
                return fine;
            }
            let t = (2 - edge) as f32 / 2.0 * 0.5; // 0.25..0.5 at border
            return match self.sample_level(l + 1, pos, normal) {
                Some(coarse) => fine * (1.0 - t) + coarse * t,
                None => fine,
            }
        }
        self.sky
    }
}
