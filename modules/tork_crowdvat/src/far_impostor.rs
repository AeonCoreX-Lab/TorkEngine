//! Far impostors for terrain / props / vegetation, and the
//! screen-space-error LOD choice between full mesh, cluster LOD,
//! impostor and culled.
//!
//! The crowd path ([`crate::lod`]) picks tiers by distance, which
//! is right for characters of roughly equal size. Far scenery is
//! not equal-sized: a 40 m cliff and a 0.4 m shrub at the same
//! distance need different representations. This module therefore
//! picks by **projected screen-space error** — how many pixels of
//! error a cheaper representation would introduce — the standard
//! metric for cluster/impostor LOD (the same formula
//! `tork_meshlet::cluster_lod` uses for cluster cuts, so a prop
//! and its clusters agree about when detail stops mattering).
//!
//! Parts:
//!
//! - **Octahedral impostor contract** ([`FarImpostorDesc`]):
//!   everything a baked far impostor must declare to be usable at
//!   runtime — atlas grid, tile size, channels, bounding sphere,
//!   geometric error, alpha cutout threshold — validated once at
//!   load/cook time, with atlas memory accounted. Playback
//!   selection ([`select_impostor_view`]) returns the nearest
//!   tile *and* its angular error, using the identical
//!   octahedral mapping as baking ([`crate::impostor`]), so bake
//!   and playback can never disagree about a direction.
//! - **Screen-error selection** ([`select_far_lod`]): pure
//!   function from (object error/size, distance, viewport) to a
//!   [`FarLodTier`], with per-kind defaults
//!   ([`FarObjectKind`]) for terrain/props/vegetation/crowd.
//! - **Hysteresis + crossfade** ([`FarLodSwitcher`]): stateful
//!   per-object switcher with a ratio dead band around the error
//!   threshold, so an object hovering at the boundary does not
//!   pop between mesh and impostor every frame, plus a crossfade
//!   factor for the transition band the renderer blends with.
//!
//! Honest limits: this is the CPU reference/contract layer. It
//! bakes nothing (see [`crate::impostor_bake`] for the atlas
//! baker) and draws nothing itself
//! ([`crate::impostor_submit`] turns the cut into instanced
//! billboard batches), and the geometric error of an impostor
//! is whatever the cook measured/declared — selection trusts the
//! descriptor, validation only checks it is well-formed.

use crate::impostor::{grid_frame, octa_decode, octa_encode};

/// What kind of far object this is. Kinds differ only in default
/// thresholds: terrain silhouettes are load-bearing (strict error,
/// late impostor), vegetation is noisy detail (loose error, early
/// impostor), props sit between, crowd keeps the character
/// numbers. A game overrides per object where it matters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FarObjectKind {
    Terrain,
    Prop,
    Vegetation,
    Crowd,
}

impl FarObjectKind {
    pub fn name(self) -> &'static str {
        match self {
            FarObjectKind::Terrain => "terrain",
            FarObjectKind::Prop => "prop",
            FarObjectKind::Vegetation => "vegetation",
            FarObjectKind::Crowd => "crowd",
        }
    }

    pub fn default_thresholds(self) -> FarLodThresholds {
        match self {
            FarObjectKind::Terrain => FarLodThresholds {
                max_error_px: 1.0,
                cull_below_px: 1.0,
                min_impostor_distance_m: 120.0,
                hysteresis_ratio: 0.2,
            },
            FarObjectKind::Prop => FarLodThresholds {
                max_error_px: 1.5,
                cull_below_px: 1.5,
                min_impostor_distance_m: 60.0,
                hysteresis_ratio: 0.2,
            },
            FarObjectKind::Vegetation => FarLodThresholds {
                max_error_px: 2.5,
                cull_below_px: 2.0,
                min_impostor_distance_m: 35.0,
                hysteresis_ratio: 0.25,
            },
            FarObjectKind::Crowd => FarLodThresholds {
                max_error_px: 1.5,
                cull_below_px: 1.0,
                min_impostor_distance_m: 60.0,
                hysteresis_ratio: 0.2,
            },
        }
    }
}

/// Representation chosen for one far object, richest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FarLodTier {
    /// Full geometry.
    FullMesh,
    /// Simplified cluster hierarchy (`tork_meshlet` cluster LOD).
    ClusterLod,
    /// Octahedral impostor billboard.
    Impostor,
    /// Not drawn (below cull size).
    Culled,
}

impl FarLodTier {
    pub fn name(self) -> &'static str {
        match self {
            FarLodTier::FullMesh => "full_mesh",
            FarLodTier::ClusterLod => "cluster_lod",
            FarLodTier::Impostor => "impostor",
            FarLodTier::Culled => "culled",
        }
    }

    /// Relative per-object frame cost in planning units (not
    /// measured GPU timings), for budget allocators.
    pub fn cost(self) -> u32 {
        match self {
            FarLodTier::FullMesh => 100,
            FarLodTier::ClusterLod => 30,
            FarLodTier::Impostor => 6,
            FarLodTier::Culled => 0,
        }
    }

    pub fn downgrade(self) -> Option<FarLodTier> {
        match self {
            FarLodTier::FullMesh => Some(FarLodTier::ClusterLod),
            FarLodTier::ClusterLod => Some(FarLodTier::Impostor),
            FarLodTier::Impostor => Some(FarLodTier::Culled),
            FarLodTier::Culled => None,
        }
    }
}

/// Selection thresholds. `max_error_px` is the screen-space error
/// budget: a cheaper representation is acceptable while its
/// projected error stays under it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FarLodThresholds {
    pub max_error_px: f32,
    /// Projected diameter (px) below which the object is culled.
    pub cull_below_px: f32,
    /// Impostors never engage closer than this, whatever the
    /// error says (parallax breaks down near the camera).
    pub min_impostor_distance_m: f32,
    /// Dead-band ratio around `max_error_px` for the switcher,
    /// clamped to [0, 0.9].
    pub hysteresis_ratio: f32,
}

impl FarLodThresholds {
    pub fn sanitised(self) -> Self {
        Self {
            max_error_px: if self.max_error_px.is_finite() {
                self.max_error_px.max(0.05)
            } else {
                1.5
            },
            cull_below_px: if self.cull_below_px.is_finite() {
                self.cull_below_px.max(0.0)
            } else {
                1.0
            },
            min_impostor_distance_m: if self.min_impostor_distance_m.is_finite() {
                self.min_impostor_distance_m.max(0.0)
            } else {
                60.0
            },
            hysteresis_ratio: if self.hysteresis_ratio.is_finite() {
                self.hysteresis_ratio.clamp(0.0, 0.9)
            } else {
                0.2
            },
        }
    }
}

/// Camera/viewport inputs for projection. `fov_y_rad` is the
/// vertical field of view; non-finite values sanitise to 60°.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewProjection {
    pub viewport_height_px: u32,
    pub fov_y_rad: f32,
}

impl Default for ViewProjection {
    fn default() -> Self {
        Self {
            viewport_height_px: 1080,
            fov_y_rad: std::f32::consts::FRAC_PI_3,
        }
    }
}

impl ViewProjection {
    /// Pixels per world unit at 1 m: `h / (2 tan(fov/2))`.
    pub fn focal_px(&self) -> f32 {
        let fov = if self.fov_y_rad.is_finite() {
            self.fov_y_rad.clamp(0.05, std::f32::consts::PI - 0.05)
        } else {
            std::f32::consts::FRAC_PI_3
        };
        self.viewport_height_px.max(1) as f32 / (2.0 * (fov * 0.5).tan())
    }

    /// Projected size (px) of a world-space length at a distance.
    /// Distance is clamped to 0.1 m so a camera inside the object
    /// yields a huge-but-finite size (full detail), never NaN.
    pub fn projected_px(&self, world_len_m: f32, distance_m: f32) -> f32 {
        if !world_len_m.is_finite() || world_len_m <= 0.0 {
            return 0.0;
        }
        let d = if distance_m.is_finite() {
            distance_m.max(0.1)
        } else {
            0.1
        };
        world_len_m * self.focal_px() / d
    }
}

/// Screen-space error (px) of a representation whose geometric
/// error is `error_m` metres, at `distance_m`. The one formula
/// shared with cluster LOD selection.
pub fn screen_error_px(error_m: f32, distance_m: f32, view: &ViewProjection) -> f32 {
    view.projected_px(error_m, distance_m)
}

/// Channels a far-impostor atlas carries. Albedo+coverage is the
/// minimum; normal makes it lightable, depth enables parallax
/// offset. A descriptor claiming neither normal nor depth is a
/// flat sprite and must say so via `unlit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImpostorChannels {
    pub albedo_coverage: bool,
    pub normal: bool,
    pub depth: bool,
    /// Lighting baked into albedo; no normal channel expected.
    pub unlit: bool,
}

impl Default for ImpostorChannels {
    fn default() -> Self {
        Self {
            albedo_coverage: true,
            normal: true,
            depth: true,
            unlit: false,
        }
    }
}

impl ImpostorChannels {
    /// Bytes per texel across all channel textures (RGBA8 albedo,
    /// RGBA8 normal, R16 depth), uncompressed planning figure.
    pub fn bytes_per_texel(&self) -> u64 {
        let mut b = 0;
        if self.albedo_coverage {
            b += 4;
        }
        if self.normal {
            b += 4;
        }
        if self.depth {
            b += 2;
        }
        b
    }
}

/// Why a far-impostor descriptor is not usable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FarImpostorError {
    EmptyGrid,
    TileTooSmall,
    AtlasTooLarge { width: u32, height: u32, cap: u32 },
    NoAlbedoChannel,
    LitWithoutNormal,
    BadBounds,
    BadGeometricError,
    BadAlphaThreshold,
}

/// The octahedral far-impostor contract: a baked atlas plus the
/// numbers runtime selection needs. Produced by the cook step
/// (which bakes via [`crate::impostor_bake`]), validated here,
/// consumed by selection and the renderer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FarImpostorDesc {
    pub kind: FarObjectKind,
    /// Octahedral atlas grid (columns x rows of view tiles).
    pub cols: u32,
    pub rows: u32,
    /// Texels per tile edge.
    pub tile_size: u32,
    pub channels: ImpostorChannels,
    /// Bounding sphere of the source object (world/object space).
    pub center: [f32; 3],
    pub radius_m: f32,
    /// Worst-case geometric deviation of the impostor from the
    /// source mesh, metres, as measured/declared by the cook.
    /// This is the error screen-space selection projects.
    pub geometric_error_m: f32,
    /// Alpha cutout threshold in (0, 1].
    pub alpha_threshold: f32,
}

impl FarImpostorDesc {
    /// Validate the contract. `max_texture_dim` is the device cap
    /// (e.g. 8192/16384); atlas dimensions must fit it.
    pub fn validate(&self, max_texture_dim: u32) -> Result<(), FarImpostorError> {
        if self.cols == 0 || self.rows == 0 {
            return Err(FarImpostorError::EmptyGrid);
        }
        if self.tile_size < 8 {
            return Err(FarImpostorError::TileTooSmall);
        }
        let width = self.cols.saturating_mul(self.tile_size);
        let height = self.rows.saturating_mul(self.tile_size);
        if width > max_texture_dim || height > max_texture_dim {
            return Err(FarImpostorError::AtlasTooLarge {
                width,
                height,
                cap: max_texture_dim,
            });
        }
        if !self.channels.albedo_coverage {
            return Err(FarImpostorError::NoAlbedoChannel);
        }
        if !self.channels.unlit && !self.channels.normal {
            return Err(FarImpostorError::LitWithoutNormal);
        }
        if !self.center.iter().all(|v| v.is_finite())
            || !self.radius_m.is_finite()
            || self.radius_m <= 0.0
        {
            return Err(FarImpostorError::BadBounds);
        }
        if !self.geometric_error_m.is_finite() || self.geometric_error_m < 0.0 {
            return Err(FarImpostorError::BadGeometricError);
        }
        if !self.alpha_threshold.is_finite()
            || self.alpha_threshold <= 0.0
            || self.alpha_threshold > 1.0
        {
            return Err(FarImpostorError::BadAlphaThreshold);
        }
        Ok(())
    }

    pub fn atlas_width(&self) -> u32 {
        self.cols.saturating_mul(self.tile_size)
    }

    pub fn atlas_height(&self) -> u32 {
        self.rows.saturating_mul(self.tile_size)
    }

    /// Uncompressed atlas memory across channels, bytes.
    pub fn atlas_bytes(&self) -> u64 {
        self.atlas_width() as u64 * self.atlas_height() as u64 * self.channels.bytes_per_texel()
    }

    /// UV rectangle (min, max) of one tile in the atlas, for the
    /// renderer's billboard shader. Tile indices clamp.
    pub fn tile_uv_rect(&self, col: u32, row: u32) -> ([f32; 2], [f32; 2]) {
        let c = col.min(self.cols.saturating_sub(1)) as f32;
        let r = row.min(self.rows.saturating_sub(1)) as f32;
        (
            [c / self.cols.max(1) as f32, r / self.rows.max(1) as f32],
            [
                (c + 1.0) / self.cols.max(1) as f32,
                (r + 1.0) / self.rows.max(1) as f32,
            ],
        )
    }
}

/// Result of octahedral playback selection for one view direction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImpostorViewSelection {
    pub col: u32,
    pub row: u32,
    /// Octahedral UV of the view direction, 0..1.
    pub uv: [f32; 2],
    /// Direction the selected tile was baked from.
    pub tile_direction: [f32; 3],
    /// Angle between view direction and tile direction, radians.
    /// This is the impostor's view-dependent error term: denser
    /// atlas grids shrink it, and selection can budget it.
    pub angular_error_rad: f32,
}

/// Select the impostor tile for a view direction (object ->
/// camera). Uses the identical encode/grid/decode path as the
/// baker, so the tile returned is the tile that was baked for
/// (nearest to) this direction, poles and fold included.
pub fn select_impostor_view(view_dir: [f32; 3], cols: u32, rows: u32) -> ImpostorViewSelection {
    let cols = cols.max(1);
    let rows = rows.max(1);
    let uv = octa_encode(view_dir);
    let (col, row) = grid_frame(uv, cols, rows);
    let tile_direction = octa_decode([
        (col as f32 + 0.5) / cols as f32,
        (row as f32 + 0.5) / rows as f32,
    ]);
    let len =
        (view_dir[0] * view_dir[0] + view_dir[1] * view_dir[1] + view_dir[2] * view_dir[2]).sqrt();
    let dir = if len > 1e-12 {
        [view_dir[0] / len, view_dir[1] / len, view_dir[2] / len]
    } else {
        [0.0, 1.0, 0.0]
    };
    let dot =
        (dir[0] * tile_direction[0] + dir[1] * tile_direction[1] + dir[2] * tile_direction[2])
            .clamp(-1.0, 1.0);
    ImpostorViewSelection {
        col,
        row,
        uv,
        tile_direction,
        angular_error_rad: dot.acos(),
    }
}

/// Inputs for one object's LOD choice. Errors are geometric
/// deviations (m) of each cheaper representation, from the cook:
/// `cluster_error_m` for the cluster-LOD cut, `impostor_error_m`
/// from the impostor descriptor. `has_impostor`/`has_cluster_lod`
/// say which representations actually exist for this object.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FarLodInput {
    pub radius_m: f32,
    pub distance_m: f32,
    pub cluster_error_m: f32,
    pub impostor_error_m: f32,
    pub has_cluster_lod: bool,
    pub has_impostor: bool,
}

/// Pure screen-error tier selection (no hysteresis).
///
/// Order: cull by projected size first; then the cheapest
/// representation whose projected error fits the budget wins,
/// with the impostor additionally gated by minimum distance.
/// If nothing cheaper fits, full mesh. An object with no cheaper
/// representations is always full mesh until culled.
pub fn select_far_lod(
    input: &FarLodInput,
    thresholds: &FarLodThresholds,
    view: &ViewProjection,
) -> FarLodTier {
    let t = thresholds.sanitised();
    let diameter_px = view.projected_px(input.radius_m.max(0.0) * 2.0, input.distance_m);
    if diameter_px < t.cull_below_px {
        return FarLodTier::Culled;
    }
    let distance = if input.distance_m.is_finite() {
        input.distance_m.max(0.0)
    } else {
        0.0
    };
    if input.has_impostor
        && distance >= t.min_impostor_distance_m
        && screen_error_px(input.impostor_error_m, distance, view) <= t.max_error_px
    {
        return FarLodTier::Impostor;
    }
    if input.has_cluster_lod
        && screen_error_px(input.cluster_error_m, distance, view) <= t.max_error_px
    {
        return FarLodTier::ClusterLod;
    }
    FarLodTier::FullMesh
}

/// Stateful per-object switcher: hysteresis dead band + crossfade.
///
/// Moving to a cheaper tier requires the projected error to be
/// under `max_error_px * (1 - ratio)`; moving back to a richer
/// tier requires it over `max_error_px * (1 + ratio)`. Inside the
/// band the current tier sticks, so boundary-hovering objects do
/// not pop. Culling uses the same idea on projected size.
/// [`Self::crossfade`] reports where in the band the object sits
/// (0 = fully richer representation, 1 = fully cheaper) for
/// renderers that blend the transition.
#[derive(Debug, Clone, Copy)]
pub struct FarLodSwitcher {
    thresholds: FarLodThresholds,
    current: FarLodTier,
    last_error_ratio: f32,
}

impl FarLodSwitcher {
    pub fn new(thresholds: FarLodThresholds, initial: &FarLodInput, view: &ViewProjection) -> Self {
        let thresholds = thresholds.sanitised();
        Self {
            current: select_far_lod(initial, &thresholds, view),
            thresholds,
            last_error_ratio: 0.0,
        }
    }

    pub fn current(&self) -> FarLodTier {
        self.current
    }

    /// Blend factor toward the cheaper representation, 0..1,
    /// from the last update's error ratio. Outside the hysteresis
    /// band it saturates; renderers may ignore it (hard switch).
    pub fn crossfade(&self) -> f32 {
        let r = self.thresholds.hysteresis_ratio.max(1e-4);
        // error_ratio 1-r -> 1 (fully cheap), 1+r -> 0 (fully rich)
        ((1.0 + r - self.last_error_ratio) / (2.0 * r)).clamp(0.0, 1.0)
    }

    pub fn update(&mut self, input: &FarLodInput, view: &ViewProjection) -> FarLodTier {
        let t = self.thresholds;
        let raw = select_far_lod(input, &t, view);
        // Track the binding error ratio for crossfade: impostor
        // error when an impostor exists, else cluster error.
        let binding_error = if input.has_impostor {
            input.impostor_error_m
        } else {
            input.cluster_error_m
        };
        self.last_error_ratio =
            screen_error_px(binding_error, input.distance_m, view) / t.max_error_px;

        if raw == self.current {
            return self.current;
        }
        let r = t.hysteresis_ratio;
        let switch = if raw > self.current {
            // Cheaper (or culled): error must be clearly inside
            // budget, or size clearly below cull.
            if raw == FarLodTier::Culled {
                let diameter_px =
                    view.projected_px(input.radius_m.max(0.0) * 2.0, input.distance_m);
                diameter_px < t.cull_below_px * (1.0 - r)
            } else {
                self.last_error_ratio < 1.0 - r
            }
        } else {
            // Richer: error must be clearly over budget, or the
            // object clearly back above cull size / inside the
            // impostor minimum distance.
            if self.current == FarLodTier::Culled {
                let diameter_px =
                    view.projected_px(input.radius_m.max(0.0) * 2.0, input.distance_m);
                diameter_px > t.cull_below_px * (1.0 + r)
            } else if self.current == FarLodTier::Impostor
                && input.distance_m < t.min_impostor_distance_m * (1.0 - r)
            {
                true
            } else {
                self.last_error_ratio > 1.0 + r
            }
        };
        if switch {
            self.current = raw;
        }
        self.current
    }
}

/// Assign far tiers under a total planning-cost budget, largest
/// projected objects first (screen-size aware, unlike the crowd
/// allocator's nearest-first): big-on-screen objects keep rich
/// representations, small ones downgrade first. Input order is
/// preserved in the result; every object gets a tier (`Culled`
/// costs nothing).
pub fn assign_far_budget(
    items: &[(u32, FarLodInput)],
    thresholds: &FarLodThresholds,
    view: &ViewProjection,
    budget_cost: u32,
) -> Vec<(u32, FarLodTier)> {
    let mut order: Vec<usize> = (0..items.len()).collect();
    let size_px =
        |i: usize| view.projected_px(items[i].1.radius_m.max(0.0) * 2.0, items[i].1.distance_m);
    order.sort_by(|&a, &b| {
        size_px(b)
            .partial_cmp(&size_px(a))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.cmp(&b))
    });
    let mut result: Vec<(u32, FarLodTier)> = items
        .iter()
        .map(|&(id, _)| (id, FarLodTier::Culled))
        .collect();
    let mut remaining = budget_cost;
    for idx in order {
        let (id, input) = &items[idx];
        let mut tier = select_far_lod(input, thresholds, view);
        // Downgrade only through representations that exist.
        while tier.cost() > remaining {
            match tier.downgrade() {
                Some(next) => {
                    tier = next;
                    if tier == FarLodTier::Impostor && !input.has_impostor {
                        tier = FarLodTier::Culled;
                    }
                    if tier == FarLodTier::ClusterLod && !input.has_cluster_lod {
                        tier = if input.has_impostor {
                            FarLodTier::Impostor
                        } else {
                            FarLodTier::Culled
                        };
                    }
                }
                None => break,
            }
        }
        remaining -= tier.cost();
        result[idx] = (*id, tier);
    }
    result
}
