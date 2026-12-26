//! Texture-group atlas packing: many small textures into shared
//! atlas pages so a Basis-cooked group uploads/transcodes once.
//!
//! Two packers, both deterministic and dependency-free:
//! - [`Packer::Shelf`]: rows ("shelves") of equal height — fast,
//!   predictable, good for similar-sized sprites/icons.
//! - [`Packer::Skyline`]: tracks the upper contour of placed rects
//!   and always fills the lowest gap — the better choice when items
//!   arrive in arbitrary order (no height sort possible). Measured
//!   on a height-sorted 1000-item batch (see bench example), Shelf
//!   wins on both occupancy and speed; pick per workload.
//!
//! Padding is explicit: every rect reserves `padding` texels on its
//! right/bottom (the mip-bleed gutter). [`gutter_for_mip_levels`]
//! sizes that gutter for a given mip depth. Rects larger than a page
//! are an error, never silently dropped; overflow opens a new page.

use crate::error::{BasisError, Result};

/// One texture to place. `id` is the caller's handle (index, name
/// hash, ...); packing never interprets it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct AtlasItem {
    pub id: u32,
    pub width: u32,
    pub height: u32,
}

/// Where one item landed. `x`/`y` address the item's own texels;
/// the padding gutter extends beyond `width`/`height`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Placement {
    pub id: u32,
    pub page: u32,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Placement {
    /// Normalised UV rect `(u0, v0, u1, v1)` within its page.
    pub fn uv(&self, page_width: u32, page_height: u32) -> (f32, f32, f32, f32) {
        (
            self.x as f32 / page_width as f32,
            self.y as f32 / page_height as f32,
            (self.x + self.width) as f32 / page_width as f32,
            (self.y + self.height) as f32 / page_height as f32,
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Packer {
    Shelf,
    Skyline,
}

#[derive(Clone, Copy, Debug)]
pub struct AtlasConfig {
    pub page_width: u32,
    pub page_height: u32,
    /// Gutter reserved right/bottom of every rect, in texels.
    pub padding: u32,
    pub packer: Packer,
    /// Sort by height (then width) descending before packing —
    /// markedly better occupancy for both packers. Placements are
    /// still returned in input order.
    pub sort_by_height: bool,
}

impl Default for AtlasConfig {
    fn default() -> Self {
        AtlasConfig {
            page_width: 2048,
            page_height: 2048,
            padding: 2,
            packer: Packer::Skyline,
            sort_by_height: true,
        }
    }
}

/// Gutter needed so mip level `levels - 1` does not bleed across
/// rects: each level halves the distance, so reserve `2^(levels-1)`.
pub fn gutter_for_mip_levels(levels: u32) -> u32 {
    if levels <= 1 {
        0
    } else {
        1u32 << (levels - 1).min(16)
    }
}

/// A packed atlas: placements in input order plus occupancy stats.
#[derive(Clone, Debug)]
pub struct Atlas {
    pub placements: Vec<Placement>,
    pub page_count: u32,
    pub config: AtlasConfig,
}

impl Atlas {
    /// Fraction of page area covered by item texels (gutter excluded).
    pub fn occupancy(&self) -> f64 {
        if self.page_count == 0 {
            return 0.0;
        }
        let used: u64 = self
            .placements
            .iter()
            .map(|p| p.width as u64 * p.height as u64)
            .sum();
        let total = self.page_count as u64
            * self.config.page_width as u64
            * self.config.page_height as u64;
        used as f64 / total as f64
    }
    pub fn placement(&self, id: u32) -> Option<&Placement> {
        self.placements.iter().find(|p| p.id == id)
    }
}

/// Pack `items` into atlas pages per `config`.
pub fn pack(items: &[AtlasItem], config: AtlasConfig) -> Result<Atlas> {
    if config.page_width == 0 || config.page_height == 0 {
        return Err(BasisError::InvalidInput("atlas page size must be > 0"));
    }
    for item in items {
        if item.width == 0 || item.height == 0 {
            return Err(BasisError::InvalidInput("atlas item size must be > 0"));
        }
        if item.width + config.padding > config.page_width
            || item.height + config.padding > config.page_height
        {
            return Err(BasisError::AtlasOverflow {
                width: item.width,
                height: item.height,
            });
        }
    }
    // Pack in sorted order, report in input order.
    let mut order: Vec<usize> = (0..items.len()).collect();
    if config.sort_by_height {
        order.sort_by(|&a, &b| {
            items[b]
                .height
                .cmp(&items[a].height)
                .then(items[b].width.cmp(&items[a].width))
                .then(a.cmp(&b))
        });
    }
    let mut placements: Vec<Option<Placement>> = vec![None; items.len()];
    let mut page = 0u32;
    let mut state = PageState::new(config);
    for &idx in &order {
        let item = items[idx];
        let (w, h) = (item.width + config.padding, item.height + config.padding);
        let pos = match state.try_place(w, h) {
            Some(pos) => pos,
            None => {
                page += 1;
                state = PageState::new(config);
                state
                    .try_place(w, h)
                    .expect("item validated to fit an empty page")
            }
        };
        placements[idx] = Some(Placement {
            id: item.id,
            page,
            x: pos.0,
            y: pos.1,
            width: item.width,
            height: item.height,
        });
    }
    Ok(Atlas {
        placements: placements.into_iter().map(Option::unwrap).collect(),
        page_count: if items.is_empty() { 0 } else { page + 1 },
        config,
    })
}

/// Per-page packing state for both algorithms.
struct PageState {
    config: AtlasConfig,
    // Shelf state.
    shelf_y: u32,
    shelf_height: u32,
    shelf_x: u32,
    // Skyline state: (x_start, width, y_top) segments, x-ordered,
    // covering the full page width.
    skyline: Vec<(u32, u32, u32)>,
}

impl PageState {
    fn new(config: AtlasConfig) -> PageState {
        PageState {
            config,
            shelf_y: 0,
            shelf_height: 0,
            shelf_x: 0,
            skyline: vec![(0, config.page_width, 0)],
        }
    }

    fn try_place(&mut self, w: u32, h: u32) -> Option<(u32, u32)> {
        match self.config.packer {
            Packer::Shelf => self.place_shelf(w, h),
            Packer::Skyline => self.place_skyline(w, h),
        }
    }

    fn place_shelf(&mut self, w: u32, h: u32) -> Option<(u32, u32)> {
        if self.shelf_x + w > self.config.page_width {
            // Close the shelf, open the next one below it.
            self.shelf_y += self.shelf_height;
            self.shelf_x = 0;
            self.shelf_height = 0;
        }
        if self.shelf_y + h > self.config.page_height {
            return None;
        }
        let pos = (self.shelf_x, self.shelf_y);
        self.shelf_x += w;
        self.shelf_height = self.shelf_height.max(h);
        Some(pos)
    }

    fn place_skyline(&mut self, w: u32, h: u32) -> Option<(u32, u32)> {
        // Lowest skyline under [x, x+w) wins; ties break leftmost.
        let mut best: Option<(u32, u32)> = None; // (y, x)
        let mut x = 0u32;
        while x + w <= self.config.page_width {
            let y = self.skyline_height(x, w);
            if y + h <= self.config.page_height
                && best.is_none_or(|(by, _)| y < by)
            {
                best = Some((y, x));
                if y == 0 {
                    break;
                }
            }
            // Advance to the next segment boundary past x.
            x = self
                .skyline
                .iter()
                .map(|&(sx, sw, _)| sx + sw)
                .filter(|&end| end > x)
                .min()
                .unwrap_or(self.config.page_width);
        }
        let (y, x) = best?;
        self.raise_skyline(x, w, y + h);
        Some((x, y))
    }


    fn skyline_height(&self, x: u32, w: u32) -> u32 {
        let mut top = 0;
        for &(sx, sw, sy) in &self.skyline {
            if sx < x + w && x < sx + sw {
                top = top.max(sy);
            }
        }
        top
    }

    fn raise_skyline(&mut self, x: u32, w: u32, new_top: u32) {
        let mut next: Vec<(u32, u32, u32)> = Vec::with_capacity(self.skyline.len() + 2);
        for &(sx, sw, sy) in &self.skyline {
            let (start, end) = (sx, sx + sw);
            if end <= x || start >= x + w {
                next.push((sx, sw, sy));
            } else {
                if start < x {
                    next.push((start, x - start, sy));
                }
                if end > x + w {
                    next.push((x + w, end - (x + w), sy));
                }
            }
        }
        next.push((x, w, new_top));
        next.sort_by_key(|&(sx, _, _)| sx);
        // Merge neighbours at the same height.
        let mut merged: Vec<(u32, u32, u32)> = Vec::with_capacity(next.len());
        for seg in next {
            match merged.last_mut() {
                Some(last) if last.2 == seg.2 && last.0 + last.1 == seg.0 => {
                    last.1 += seg.1;
                }
                _ => merged.push(seg),
            }
        }
        self.skyline = merged;
    }
}
