//! Far-impostor render submission: baked atlas + LOD cut ->
//! instanced billboard batches.
//!
//! [`crate::far_impostor`] decides *which* representation an
//! object gets; this module turns that decision into what a
//! renderer submits. One frame of submission is:
//!
//! 1. Validate every object (descriptor contract, finite
//!    transform, unique ids) — a bad object fails the whole
//!    build with its id, never a half-submitted frame.
//! 2. Frustum-cull by bounding sphere when planes are given
//!    (culled objects do not advance their LOD switcher, so
//!    re-entering the frustum resumes the previous tier).
//! 3. Run each object's hysteresis switcher
//!    ([`FarLodSwitcher`]) on the screen-space-error input, so
//!    submission inherits the anti-pop dead band and crossfade.
//! 4. Objects cut to `Impostor` become billboard instances:
//!    octahedral tile for the current view direction (the same
//!    selection the baker used), atlas UV rect, spherical
//!    billboard basis, alpha threshold and crossfade. Objects
//!    cut to `FullMesh`/`ClusterLod`/`Culled` are reported by
//!    id for the caller's own submission paths — this module
//!    never silently drops a representation it does not draw.
//! 5. Instances batch by atlas (one draw per atlas), sorted
//!    front-to-back for alpha-cutout early-z, with a hard
//!    instance cap: over cap, the smallest on-screen impostors
//!    drop first and are reported, never an arbitrary tail.
//!
//! The packed instance layout ([`ImpostorInstance::pack`]) is
//! 64 bytes: `center_radius`, `uv_min_max`, `right_alpha`,
//! `up_crossfade` — four `vec4`s a billboard vertex shader or
//! a MultiMesh custom-data path can consume directly. The
//! Godot-side consumer is `gpu/tork_impostor_submit.gd`
//! (MultiMesh + billboard shader over the baked atlas
//! textures); its selection math mirrors this module.
//!
//! Honest limits: submission *planning* is CPU work verified
//! by tests; the draw itself is the renderer's. Atlas memory
//! in stats is the uncompressed contract figure from the
//! descriptor, not a GPU allocation readback.

use std::collections::HashMap;

use crate::far_impostor::{
    select_impostor_view, FarImpostorDesc, FarImpostorError, FarLodInput, FarLodSwitcher,
    FarLodThresholds, FarLodTier, FarObjectKind, ImpostorChannels, ViewProjection,
};
use crate::impostor_bake::{basis_for_direction, ImpostorBakePlan};

/// Packed instance stride: four `vec4`s.
pub const IMPOSTOR_INSTANCE_BYTES: usize = 64;

/// One far object offered for submission. `atlas_id` groups
/// instances into draw batches; objects sharing an atlas must
/// share the descriptor's grid (the first descriptor seen for
/// an atlas defines its memory accounting).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImpostorObject {
    pub id: u32,
    pub atlas_id: u32,
    pub desc: FarImpostorDesc,
    /// World position of the object origin; the descriptor's
    /// bounding-sphere centre offsets from here, scaled.
    pub position: [f32; 3],
    /// Uniform world scale, must be finite and positive.
    pub scale: f32,
    /// Geometric error of the cluster-LOD cut, metres (cook).
    pub cluster_error_m: f32,
    pub has_cluster_lod: bool,
    /// Per-object threshold override; `None` uses the kind
    /// defaults from the descriptor.
    pub thresholds: Option<FarLodThresholds>,
}

/// Camera inputs for one submission build.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImpostorCamera {
    pub position: [f32; 3],
    pub view: ViewProjection,
    /// Frustum planes `[nx, ny, nz, d]` with `n·p + d >= -r`
    /// meaning visible. `None` disables frustum culling (the
    /// caller culls elsewhere, e.g. GPU Hi-Z).
    pub frustum_planes: Option<[[f32; 4]; 6]>,
}

impl Default for ImpostorCamera {
    fn default() -> Self {
        Self {
            position: [0.0, 0.0, 0.0],
            view: ViewProjection::default(),
            frustum_planes: None,
        }
    }
}

/// Submission limits and ordering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubmissionConfig {
    /// Hard cap on submitted impostor instances per frame.
    pub max_instances: u32,
    /// Device texture-dimension cap for descriptor validation.
    pub max_texture_dim: u32,
    /// Front-to-back (alpha-cutout early-z) when true,
    /// back-to-front (blended crossfade) when false.
    pub sort_front_to_back: bool,
}

impl Default for SubmissionConfig {
    fn default() -> Self {
        Self {
            max_instances: 65_536,
            max_texture_dim: 8192,
            sort_front_to_back: true,
        }
    }
}

/// One billboard instance ready for the renderer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImpostorInstance {
    pub object_id: u32,
    pub atlas_id: u32,
    /// World bounding-sphere centre (billboard centre).
    pub center: [f32; 3],
    pub radius_m: f32,
    pub tile_col: u32,
    pub tile_row: u32,
    pub uv_min: [f32; 2],
    pub uv_max: [f32; 2],
    pub alpha_threshold: f32,
    /// Hysteresis crossfade toward the cheaper representation,
    /// 0..1 (1 = fully impostor).
    pub crossfade: f32,
    /// Angle between view direction and the tile's baked
    /// direction, radians — the view-dependent error term.
    pub angular_error_rad: f32,
    pub screen_diameter_px: f32,
    pub distance_m: f32,
    /// Spherical billboard basis (unit vectors).
    pub right: [f32; 3],
    pub up: [f32; 3],
}

impl ImpostorInstance {
    /// Packed GPU layout, four `vec4`s / 64 bytes:
    /// `[center.xyz, radius]`, `[uv_min.xy, uv_max.xy]`,
    /// `[right.xyz, alpha_threshold]`, `[up.xyz, crossfade]`.
    pub fn pack(&self) -> [[f32; 4]; 4] {
        [
            [
                self.center[0],
                self.center[1],
                self.center[2],
                self.radius_m,
            ],
            [
                self.uv_min[0],
                self.uv_min[1],
                self.uv_max[0],
                self.uv_max[1],
            ],
            [
                self.right[0],
                self.right[1],
                self.right[2],
                self.alpha_threshold,
            ],
            [self.up[0], self.up[1], self.up[2], self.crossfade],
        ]
    }
}

/// Instances sharing one atlas: one instanced draw.
#[derive(Debug, Clone, PartialEq)]
pub struct ImpostorBatch {
    pub atlas_id: u32,
    pub instances: Vec<ImpostorInstance>,
}

impl ImpostorBatch {
    pub fn pack_instances(&self) -> Vec<[f32; 4]> {
        let mut packed = Vec::with_capacity(self.instances.len() * 4);
        for instance in &self.instances {
            packed.extend_from_slice(&instance.pack());
        }
        packed
    }
}

/// Frame submission accounting. Counts are exact for the
/// build; `atlas_bytes` is the uncompressed contract figure
/// summed over distinct atlases offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SubmissionStats {
    pub objects: u32,
    pub impostor_instances: u32,
    pub full_mesh: u32,
    pub cluster_lod: u32,
    pub culled: u32,
    pub frustum_culled: u32,
    pub dropped_over_cap: u32,
    /// One instanced draw per non-empty batch.
    pub draw_calls: u32,
    pub instance_bytes: u64,
    pub atlas_bytes: u64,
}

/// The result of one submission build. Every offered object
/// appears in exactly one of: a batch instance,
/// `full_mesh_ids`, `cluster_lod_ids`, `culled_ids`,
/// `frustum_culled_ids`, or `dropped_over_cap_ids`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ImpostorSubmission {
    pub batches: Vec<ImpostorBatch>,
    pub full_mesh_ids: Vec<u32>,
    pub cluster_lod_ids: Vec<u32>,
    pub culled_ids: Vec<u32>,
    pub frustum_culled_ids: Vec<u32>,
    pub dropped_over_cap_ids: Vec<u32>,
    pub stats: SubmissionStats,
}

/// Why a submission build was refused. The object id is always
/// named so a cook/registration bug is findable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubmissionError {
    DuplicateId { id: u32 },
    InvalidDescriptor { id: u32, error: FarImpostorError },
    BadTransform { id: u32 },
    BadCamera,
}

impl std::fmt::Display for SubmissionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SubmissionError::DuplicateId { id } => {
                write!(f, "duplicate impostor object id {id}")
            }
            SubmissionError::InvalidDescriptor { id, error } => {
                write!(f, "object {id}: invalid impostor descriptor {error:?}")
            }
            SubmissionError::BadTransform { id } => {
                write!(f, "object {id}: non-finite position or bad scale")
            }
            SubmissionError::BadCamera => {
                write!(f, "non-finite camera position or frustum plane")
            }
        }
    }
}

impl std::error::Error for SubmissionError {}

/// Descriptor for a baked atlas: the bake plan already knows
/// grid, tile size and bounds, so the contract is derived, not
/// re-typed. `geometric_error_m` is the cook's measured or
/// estimated deviation (see [`estimate_geometric_error_m`]).
pub fn desc_from_bake_plan(
    plan: &ImpostorBakePlan,
    kind: FarObjectKind,
    geometric_error_m: f32,
    alpha_threshold: f32,
) -> FarImpostorDesc {
    FarImpostorDesc {
        kind,
        cols: plan.cols,
        rows: plan.rows,
        tile_size: plan.tile_size,
        channels: ImpostorChannels::default(),
        center: plan.center,
        radius_m: plan.radius,
        geometric_error_m,
        alpha_threshold,
    }
}

/// Conservative geometric-error estimate for a baked impostor
/// when the cook has not measured one: one tile texel of
/// footprint (`2r / tile_size`) plus the worst tile-centre
/// angular deviation acting at the bounding radius. This is
/// an estimate for selection budgeting, labelled as such;
/// a measured cook error always wins when available.
pub fn estimate_geometric_error_m(radius_m: f32, cols: u32, rows: u32, tile_size: u32) -> f32 {
    if !radius_m.is_finite() || radius_m <= 0.0 {
        return 0.0;
    }
    let texel = 2.0 * radius_m / tile_size.max(1) as f32;
    // Octahedral grid angular step, worst axis.
    let step = std::f32::consts::PI / cols.max(rows).max(1) as f32;
    texel + radius_m * (step * 0.5).sin()
}

/// Stateful submitter: owns the per-object LOD switchers so
/// hysteresis/crossfade persist across frames. Switchers for
/// objects that stop being offered are dropped, bounding
/// memory to the live object set.
#[derive(Debug, Clone)]
pub struct ImpostorSubmitter {
    config: SubmissionConfig,
    switchers: HashMap<u32, FarLodSwitcher>,
}

impl ImpostorSubmitter {
    pub fn new(config: SubmissionConfig) -> Self {
        Self {
            config,
            switchers: HashMap::new(),
        }
    }

    pub fn config(&self) -> SubmissionConfig {
        self.config
    }

    pub fn tracked_objects(&self) -> usize {
        self.switchers.len()
    }

    /// Forget one object's switcher (despawn): its next offer
    /// starts from the pure selection again.
    pub fn forget(&mut self, id: u32) {
        self.switchers.remove(&id);
    }

    pub fn build(
        &mut self,
        objects: &[ImpostorObject],
        camera: &ImpostorCamera,
    ) -> Result<ImpostorSubmission, SubmissionError> {
        // Validate everything before mutating any switcher, so
        // a refused build leaves hysteresis state untouched.
        if !camera.position.iter().all(|v| v.is_finite()) {
            return Err(SubmissionError::BadCamera);
        }
        if let Some(planes) = &camera.frustum_planes {
            if !planes.iter().flatten().all(|v| v.is_finite()) {
                return Err(SubmissionError::BadCamera);
            }
        }
        let mut seen = std::collections::HashSet::with_capacity(objects.len());
        for object in objects {
            if !seen.insert(object.id) {
                return Err(SubmissionError::DuplicateId { id: object.id });
            }
            object
                .desc
                .validate(self.config.max_texture_dim)
                .map_err(|error| SubmissionError::InvalidDescriptor {
                    id: object.id,
                    error,
                })?;
            if !object.position.iter().all(|v| v.is_finite())
                || !object.scale.is_finite()
                || object.scale <= 0.0
                || !object.cluster_error_m.is_finite()
                || object.cluster_error_m < 0.0
            {
                return Err(SubmissionError::BadTransform { id: object.id });
            }
        }
        // Bound switcher memory to the live set.
        self.switchers.retain(|id, _| seen.contains(id));

        let mut submission = ImpostorSubmission::default();
        submission.stats.objects = objects.len() as u32;
        let mut atlas_bytes: HashMap<u32, u64> = HashMap::new();
        let mut instances: Vec<ImpostorInstance> = Vec::new();

        for object in objects {
            atlas_bytes
                .entry(object.atlas_id)
                .or_insert_with(|| object.desc.atlas_bytes());
            let center = [
                object.position[0] + object.desc.center[0] * object.scale,
                object.position[1] + object.desc.center[1] * object.scale,
                object.position[2] + object.desc.center[2] * object.scale,
            ];
            let radius = object.desc.radius_m * object.scale;
            if let Some(planes) = &camera.frustum_planes {
                let outside = planes.iter().any(|plane| {
                    plane[0] * center[0] + plane[1] * center[1] + plane[2] * center[2] + plane[3]
                        < -radius
                });
                if outside {
                    submission.frustum_culled_ids.push(object.id);
                    continue;
                }
            }
            let to_camera = [
                camera.position[0] - center[0],
                camera.position[1] - center[1],
                camera.position[2] - center[2],
            ];
            let distance = (to_camera[0] * to_camera[0]
                + to_camera[1] * to_camera[1]
                + to_camera[2] * to_camera[2])
                .sqrt();
            let input = FarLodInput {
                radius_m: radius,
                distance_m: distance,
                cluster_error_m: object.cluster_error_m * object.scale,
                impostor_error_m: object.desc.geometric_error_m * object.scale,
                has_cluster_lod: object.has_cluster_lod,
                has_impostor: true,
            };
            let thresholds = object
                .thresholds
                .unwrap_or_else(|| object.desc.kind.default_thresholds());
            let switcher = self
                .switchers
                .entry(object.id)
                .or_insert_with(|| FarLodSwitcher::new(thresholds, &input, &camera.view));
            let tier = switcher.update(&input, &camera.view);
            match tier {
                FarLodTier::FullMesh => submission.full_mesh_ids.push(object.id),
                FarLodTier::ClusterLod => submission.cluster_lod_ids.push(object.id),
                FarLodTier::Culled => submission.culled_ids.push(object.id),
                FarLodTier::Impostor => {
                    let view_dir = if distance > 1e-9 {
                        [
                            to_camera[0] / distance,
                            to_camera[1] / distance,
                            to_camera[2] / distance,
                        ]
                    } else {
                        [0.0, 1.0, 0.0]
                    };
                    let selection =
                        select_impostor_view(view_dir, object.desc.cols, object.desc.rows);
                    let (uv_min, uv_max) = object.desc.tile_uv_rect(selection.col, selection.row);
                    let (right, up, _forward) = basis_for_direction(view_dir);
                    instances.push(ImpostorInstance {
                        object_id: object.id,
                        atlas_id: object.atlas_id,
                        center,
                        radius_m: radius,
                        tile_col: selection.col,
                        tile_row: selection.row,
                        uv_min,
                        uv_max,
                        alpha_threshold: object.desc.alpha_threshold,
                        crossfade: switcher.crossfade(),
                        angular_error_rad: selection.angular_error_rad,
                        screen_diameter_px: camera.view.projected_px(radius * 2.0, distance),
                        distance_m: distance,
                        right,
                        up,
                    });
                }
            }
        }

        // Instance cap: keep the largest on screen, report the
        // rest. Deterministic tie-break by object id.
        let cap = self.config.max_instances as usize;
        if instances.len() > cap {
            instances.sort_by(|a, b| {
                b.screen_diameter_px
                    .partial_cmp(&a.screen_diameter_px)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then(a.object_id.cmp(&b.object_id))
            });
            let dropped: Vec<ImpostorInstance> = instances.split_off(cap);
            submission.dropped_over_cap_ids = dropped.iter().map(|i| i.object_id).collect();
            submission.dropped_over_cap_ids.sort_unstable();
        }

        // Batch by atlas, deterministic order inside and out.
        instances.sort_by(|a, b| {
            let by_atlas = a.atlas_id.cmp(&b.atlas_id);
            if by_atlas != std::cmp::Ordering::Equal {
                return by_atlas;
            }
            let by_distance = if self.config.sort_front_to_back {
                a.distance_m.partial_cmp(&b.distance_m)
            } else {
                b.distance_m.partial_cmp(&a.distance_m)
            }
            .unwrap_or(std::cmp::Ordering::Equal);
            by_distance.then(a.object_id.cmp(&b.object_id))
        });
        for instance in instances {
            match submission.batches.last_mut() {
                Some(batch) if batch.atlas_id == instance.atlas_id => {
                    batch.instances.push(instance)
                }
                _ => submission.batches.push(ImpostorBatch {
                    atlas_id: instance.atlas_id,
                    instances: vec![instance],
                }),
            }
        }

        submission.stats.impostor_instances = submission
            .batches
            .iter()
            .map(|b| b.instances.len() as u32)
            .sum();
        submission.stats.full_mesh = submission.full_mesh_ids.len() as u32;
        submission.stats.cluster_lod = submission.cluster_lod_ids.len() as u32;
        submission.stats.culled = submission.culled_ids.len() as u32;
        submission.stats.frustum_culled = submission.frustum_culled_ids.len() as u32;
        submission.stats.dropped_over_cap = submission.dropped_over_cap_ids.len() as u32;
        submission.stats.draw_calls = submission.batches.len() as u32;
        submission.stats.instance_bytes =
            submission.stats.impostor_instances as u64 * IMPOSTOR_INSTANCE_BYTES as u64;
        submission.stats.atlas_bytes = atlas_bytes.values().sum();
        Ok(submission)
    }
}

/// One-shot submission without hysteresis history (cook-time
/// previews, tests, first frame). Stateful callers should keep
/// an [`ImpostorSubmitter`] so tiers do not pop at boundaries.
pub fn build_impostor_submission(
    objects: &[ImpostorObject],
    camera: &ImpostorCamera,
    config: SubmissionConfig,
) -> Result<ImpostorSubmission, SubmissionError> {
    ImpostorSubmitter::new(config).build(objects, camera)
}
