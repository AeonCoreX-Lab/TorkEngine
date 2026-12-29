//! Runtime GI tier choice: one interface, a scalability ladder.
//!
//! [`GiMode`] already names the GI paths the frame graph can wire
//! (screen-space gather, radiance cascades, the two-level
//! radiance-cache tier, SSGI, and the two combined modes). What was
//! missing is the *runtime choice* between them: which tier a given
//! device/project/scene should run, what it is expected to cost,
//! when a running game may switch tiers without hitching or
//! oscillating, and what a debug overlay may rely on seeing.
//!
//! This module is that contract, in three parts:
//!
//! - **Selection** ([`select_gi_tier`]): a pure function from
//!   (requested tier, world-GI preference, user override, device
//!   capabilities, scene size, frame budget) to a [`GiSelection`].
//!   Hard capability limits (no world-GI support, VRAM gate, world
//!   GI disabled by the project) always cap the result, including
//!   a user override; the frame budget caps everything except an
//!   explicit user override, which is honoured and flagged
//!   `over_budget` instead of silently ignored. Every cap that
//!   changed the answer is recorded as a [`GiDowngradeReason`], so
//!   "why is GI on Low?" is always answerable from data, never a
//!   guess.
//! - **Cost model** ([`estimate_gi_cost`]): deterministic planning
//!   estimates (relative units, estimated milliseconds at a stated
//!   reference, estimated memory) derived from resolution, brick
//!   and triangle counts. These are *planning numbers for tier
//!   choice and budget UIs*, calibrated to the pass structure, not
//!   measured GPU timings. Measured costs live in
//!   [`crate::gi_cost`]: timestamp samples with provenance,
//!   calibration back into this selection, and switcher gates.
//! - **Switching** ([`GiTierSwitcher`]): frame-time driven
//!   promotion/demotion with asymmetric hysteresis (demote fast,
//!   promote slow), a minimum dwell between switches, and switches
//!   that only take effect when the caller polls at a frame
//!   boundary. A user setting change forces the next boundary.
//!
//! The debug contract is [`GiDebugSnapshot`]: a stable
//! `key=value` line ([`GiDebugSnapshot::to_debug_line`]) whose keys
//! never change meaning, so overlays, logs and tests can parse it.
//!
//! Applying a selection is [`GiSelection::apply_to`], which writes
//! the mode and its sizing parameters into a [`FrameConfig`]; the
//! caller rebuilds the frame graph from that config at the same
//! frame boundary. This module dispatches nothing on a GPU.

use crate::preset::{FrameConfig, GiMode};

/// Quality tier on the GI scalability ladder, ordered
/// `Low < Medium < High < Ultra`.
///
/// The ladder is deliberately *not* "six modes in a row": Cascade
/// and Brixel are alternative world-GI implementations at the same
/// rung (see [`WorldGiPreference`]), not successive quality steps.
/// The rungs are:
///
/// - `Low` — screen-space gather only. The standardised default;
///   runs anywhere, no voxelisation, no registered mesh needed.
/// - `Medium` — SSGI ray march + denoise. Screen-space detail, no
///   world-space bounce, still no voxelisation.
/// - `High` — world GI (cascade or brixel) without SSGI.
/// - `Ultra` — world GI plus SSGI detail on top.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum GiTier {
    #[default]
    Low,
    Medium,
    High,
    Ultra,
}

impl GiTier {
    pub const ALL: [GiTier; 4] = [GiTier::Low, GiTier::Medium, GiTier::High, GiTier::Ultra];

    pub fn name(self) -> &'static str {
        match self {
            GiTier::Low => "low",
            GiTier::Medium => "medium",
            GiTier::High => "high",
            GiTier::Ultra => "ultra",
        }
    }

    /// One rung up, saturating at `Ultra`.
    pub fn stepped_up(self) -> GiTier {
        match self {
            GiTier::Low => GiTier::Medium,
            GiTier::Medium => GiTier::High,
            GiTier::High => GiTier::Ultra,
            GiTier::Ultra => GiTier::Ultra,
        }
    }

    /// One rung down, saturating at `Low`.
    pub fn stepped_down(self) -> GiTier {
        match self {
            GiTier::Low => GiTier::Low,
            GiTier::Medium => GiTier::Low,
            GiTier::High => GiTier::Medium,
            GiTier::Ultra => GiTier::High,
        }
    }

    /// The mode this rung runs for a world-GI preference.
    pub fn mode(self, preference: WorldGiPreference) -> GiMode {
        match (self, preference) {
            (GiTier::Low, _) => GiMode::ScreenSpace,
            (GiTier::Medium, _) => GiMode::Ssgi,
            (GiTier::High, WorldGiPreference::Cascade) => GiMode::Cascade,
            (GiTier::High, WorldGiPreference::Brixel) => GiMode::Brixel,
            (GiTier::Ultra, WorldGiPreference::Cascade) => GiMode::CascadeSsgi,
            (GiTier::Ultra, WorldGiPreference::Brixel) => GiMode::BrixelSsgi,
        }
    }

    /// Minimum effective VRAM (MiB) the rung's buffers assume.
    /// A device below the gate is capped, not allowed to OOM.
    pub fn min_vram_mb(self) -> u32 {
        match self {
            GiTier::Low => 0,
            GiTier::Medium => 1024,
            GiTier::High => 2048,
            GiTier::Ultra => 4096,
        }
    }

    /// Whether the rung needs world GI (voxelised bricks + a
    /// registered mesh).
    pub fn needs_world_gi(self) -> bool {
        matches!(self, GiTier::High | GiTier::Ultra)
    }
}

impl GiMode {
    pub const ALL: [GiMode; 6] = [
        GiMode::ScreenSpace,
        GiMode::Cascade,
        GiMode::Brixel,
        GiMode::Ssgi,
        GiMode::CascadeSsgi,
        GiMode::BrixelSsgi,
    ];

    /// Stable index into per-mode tables (measured costs,
    /// predictions). Matches `ALL` order; do not reorder.
    pub fn index(self) -> usize {
        match self {
            GiMode::ScreenSpace => 0,
            GiMode::Cascade => 1,
            GiMode::Brixel => 2,
            GiMode::Ssgi => 3,
            GiMode::CascadeSsgi => 4,
            GiMode::BrixelSsgi => 5,
        }
    }

    /// Stable lowercase name for debug output and config files.
    /// These strings are part of the debug contract; do not rename.
    pub fn name(self) -> &'static str {
        match self {
            GiMode::ScreenSpace => "screen_space",
            GiMode::Cascade => "cascade",
            GiMode::Brixel => "brixel",
            GiMode::Ssgi => "ssgi",
            GiMode::CascadeSsgi => "cascade_ssgi",
            GiMode::BrixelSsgi => "brixel_ssgi",
        }
    }

    /// Parse a [`GiMode::name`] string. Unknown names are `None`,
    /// never a silent default.
    pub fn from_name(name: &str) -> Option<GiMode> {
        match name {
            "screen_space" => Some(GiMode::ScreenSpace),
            "cascade" => Some(GiMode::Cascade),
            "brixel" => Some(GiMode::Brixel),
            "ssgi" => Some(GiMode::Ssgi),
            "cascade_ssgi" => Some(GiMode::CascadeSsgi),
            "brixel_ssgi" => Some(GiMode::BrixelSsgi),
            _ => None,
        }
    }

    /// The ladder rung this mode sits on, whichever world-GI
    /// implementation it uses.
    pub fn tier(self) -> GiTier {
        match self {
            GiMode::ScreenSpace => GiTier::Low,
            GiMode::Ssgi => GiTier::Medium,
            GiMode::Cascade | GiMode::Brixel => GiTier::High,
            GiMode::CascadeSsgi | GiMode::BrixelSsgi => GiTier::Ultra,
        }
    }

    /// Same rung, the other world-GI implementation (or `self`
    /// for the screen-space rungs, which have no alternative).
    pub fn with_preference(self, preference: WorldGiPreference) -> GiMode {
        self.tier().mode(preference)
    }
}

/// Which world-GI implementation the High/Ultra rungs use.
/// `Brixel` (two-level radiance cache) is the default for dynamic
/// scenes; `Cascade` (radiance cascades) suits static/analytic
/// scenes. This is a project choice, not a quality step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WorldGiPreference {
    Cascade,
    #[default]
    Brixel,
}

impl WorldGiPreference {
    pub fn name(self) -> &'static str {
        match self {
            WorldGiPreference::Cascade => "cascade",
            WorldGiPreference::Brixel => "brixel",
        }
    }
}

/// What the device can actually run. Filled by the platform layer
/// from RenderingDevice/OS queries; this crate probes nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GiDeviceCaps {
    /// Compute + storage-buffer support and a registered mesh to
    /// voxelise. Without it, world GI cannot run at any tier.
    pub world_gi_supported: bool,
    /// Effective VRAM available to the game, MiB. `0` = unknown,
    /// which gates like a small device (start low, earn up).
    pub vram_mb: u32,
    /// Mobile/tile-based GPU: SSGI ray marches and large probe
    /// grids cost disproportionately; sizing parameters shrink.
    pub mobile: bool,
}

impl Default for GiDeviceCaps {
    /// Conservative: unknown device starts on the cheap default.
    fn default() -> Self {
        Self {
            world_gi_supported: false,
            vram_mb: 0,
            mobile: false,
        }
    }
}

/// Scene/render inputs the cost model and sizing depend on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GiSceneSize {
    pub width: u32,
    pub height: u32,
    /// Allocated SDF bricks (world GI dispatch sizing).
    pub allocated_bricks: u32,
    /// Registered triangles (voxelisation dispatch sizing).
    pub triangle_count: u32,
}

impl Default for GiSceneSize {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1080,
            allocated_bricks: 1024,
            triangle_count: 4096,
        }
    }
}

/// Everything a caller asks for. `desired_tier` is the project's
/// quality setting; `user_override` is an explicit per-user mode
/// choice (settings menu) and outranks the tier and the budget,
/// but never the hard capability caps.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GiTierRequest {
    pub desired_tier: GiTier,
    pub preference: WorldGiPreference,
    pub user_override: Option<GiMode>,
    /// Project switch: forbid world GI entirely (e.g. a 2D game).
    pub allow_world_gi: bool,
    /// Project switch: forbid SSGI (e.g. a stylised look).
    pub allow_ssgi: bool,
    /// GI frame budget in milliseconds. `None` = no budget cap.
    /// Non-finite or non-positive values are treated as `None`
    /// and flagged, never as a zero budget that forces Low.
    pub budget_ms: Option<f32>,
}

impl Default for GiTierRequest {
    fn default() -> Self {
        Self {
            desired_tier: GiTier::Low,
            preference: WorldGiPreference::default(),
            user_override: None,
            allow_world_gi: true,
            allow_ssgi: true,
            budget_ms: None,
        }
    }
}

/// Why the selected mode is below what was asked for. Recorded in
/// the order caps were applied; empty means "exactly as asked".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GiDowngradeReason {
    /// Device cannot run world GI (no compute/storage/mesh).
    WorldGiUnsupported,
    /// Project disabled world GI.
    WorldGiDisabled,
    /// Project disabled SSGI.
    SsgiDisabled,
    /// Effective VRAM below the rung's gate.
    VramGate,
    /// Estimated cost over the frame budget.
    OverBudget,
    /// Budget value was non-finite/non-positive and ignored.
    InvalidBudgetIgnored,
}

impl GiDowngradeReason {
    pub fn name(self) -> &'static str {
        match self {
            GiDowngradeReason::WorldGiUnsupported => "world_gi_unsupported",
            GiDowngradeReason::WorldGiDisabled => "world_gi_disabled",
            GiDowngradeReason::SsgiDisabled => "ssgi_disabled",
            GiDowngradeReason::VramGate => "vram_gate",
            GiDowngradeReason::OverBudget => "over_budget",
            GiDowngradeReason::InvalidBudgetIgnored => "invalid_budget_ignored",
        }
    }
}

/// Deterministic planning cost for one mode at one scene size.
///
/// `relative_units` is normalised so screen-space gather at
/// 1920x1080 is 1.0. `est_ms` is the same model expressed against
/// a stated reference (screen-space gather = 0.35 ms at 1080p on
/// a mid desktop GPU) purely so budgets can be written in ms;
/// it is a planning estimate, not a measurement, and the runtime
/// switcher exists to correct it from real frame times.
/// `memory_mb` estimates the mode's own buffers (brick atlas,
/// probe/ray buffers, caches, screen targets), not the scene.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GiCostEstimate {
    pub relative_units: f32,
    pub est_ms: f32,
    pub memory_mb: f32,
    /// Number of GI passes the frame graph will wire.
    pub pass_count: u32,
}

/// Reference cost of screen-space gather at 1080p, milliseconds.
/// A planning anchor, documented as such wherever it surfaces.
pub const SCREEN_SPACE_REFERENCE_MS: f32 = 0.35;

/// Estimate the planning cost of `mode` for `scene`.
///
/// The model is monotone in every input (resolution, bricks,
/// triangles) and additive over the mode's components, so a
/// combined mode always costs more than either part alone and
/// the ladder's rungs cost strictly more as they rise at fixed
/// preference. Tests assert both properties; a future recalibration
/// must keep them.
pub fn estimate_gi_cost(mode: GiMode, scene: &GiSceneSize) -> GiCostEstimate {
    let pixels = (scene.width.max(1) as f64) * (scene.height.max(1) as f64);
    let pixel_scale = (pixels / (1920.0 * 1080.0)) as f32;
    let bricks = scene.allocated_bricks as f32;
    let triangles = scene.triangle_count as f32;

    // Component costs in relative units (screen-space gather at
    // 1080p = 1.0). Screen-space terms scale with pixels; world
    // terms scale with bricks/triangles and only weakly with
    // pixels (the resolve/sample pass).
    let gather = 1.0 * pixel_scale;
    let ssgi = 1.4 * pixel_scale;
    let voxelise = 0.15 + triangles / 262_144.0;
    let cascade = voxelise + 0.9 + bricks / 4096.0 + 0.35 * pixel_scale;
    let brixel = voxelise + 0.7 + bricks / 3072.0 + 0.55 * pixel_scale;

    let (relative_units, pass_count) = match mode {
        GiMode::ScreenSpace => (gather, 1),
        GiMode::Ssgi => (ssgi, 2),
        GiMode::Cascade => (cascade, 10), // voxelise+4 classify+4 cascade+sample
        GiMode::Brixel => (brixel, 8),
        GiMode::CascadeSsgi => (cascade + ssgi, 12),
        GiMode::BrixelSsgi => (brixel + ssgi, 10),
    };

    // Memory: screen targets ~16 bytes/pixel for SSGI (ray march +
    // denoise history), 4 for gather; brick atlas 8^3 voxels at
    // 16 bytes = 8 KiB/brick; brixel adds 4^3 radiance texels
    // (16 B) + SH record (~256 B) per brick; cascade probe/ray
    // buffers budgeted at 2 KiB/brick-equivalent. Planning only.
    let screen_mb = match mode {
        GiMode::ScreenSpace => pixels as f32 * 4.0 / 1_048_576.0,
        _ if mode.uses_ssgi() => pixels as f32 * 16.0 / 1_048_576.0,
        _ => pixels as f32 * 8.0 / 1_048_576.0,
    };
    let world_mb = if mode.uses_cascade() {
        bricks * (8192.0 + 2048.0) / 1_048_576.0
    } else if mode.uses_brixel() {
        bricks * (8192.0 + 1024.0 + 256.0) / 1_048_576.0
    } else {
        0.0
    };

    GiCostEstimate {
        relative_units,
        est_ms: relative_units * SCREEN_SPACE_REFERENCE_MS,
        memory_mb: screen_mb + world_mb,
        pass_count,
    }
}

/// Sizing parameters for the selected mode, written into
/// [`FrameConfig`] by [`GiSelection::apply_to`]. Mobile devices
/// and lower rungs get coarser probes; values stay inside the
/// clamps `standard_frame` already applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GiSizing {
    pub cascade_levels: u32,
    pub brixel_probe_tile: u32,
    pub brixel_octa_res: u32,
}

fn sizing_for(tier: GiTier, caps: &GiDeviceCaps) -> GiSizing {
    match (tier, caps.mobile) {
        (GiTier::Ultra, false) => GiSizing {
            cascade_levels: 5,
            brixel_probe_tile: 12,
            brixel_octa_res: 8,
        },
        (GiTier::Ultra, true) => GiSizing {
            cascade_levels: 4,
            brixel_probe_tile: 16,
            brixel_octa_res: 8,
        },
        (GiTier::High, false) => GiSizing {
            cascade_levels: 4,
            brixel_probe_tile: 16,
            brixel_octa_res: 8,
        },
        (GiTier::High, true) => GiSizing {
            cascade_levels: 3,
            brixel_probe_tile: 24,
            brixel_octa_res: 4,
        },
        _ => GiSizing {
            cascade_levels: 4,
            brixel_probe_tile: 16,
            brixel_octa_res: 8,
        },
    }
}

/// The result of [`select_gi_tier`]: what to run, what it should
/// cost, and exactly why it is not more.
#[derive(Debug, Clone, PartialEq)]
pub struct GiSelection {
    pub mode: GiMode,
    /// Rung of `mode` (may be below the requested tier).
    pub tier: GiTier,
    pub preference: WorldGiPreference,
    pub sizing: GiSizing,
    pub cost: GiCostEstimate,
    /// Caps that changed the answer, in application order.
    pub downgrades: Vec<GiDowngradeReason>,
    /// True when a user override was honoured over the budget.
    pub over_budget: bool,
    /// True when `mode` came from the user override.
    pub from_override: bool,
}

impl GiSelection {
    /// Write this selection into a frame config. Only GI fields
    /// change; resolution and other stages are the caller's.
    pub fn apply_to(&self, config: &mut FrameConfig) {
        config.gi = true;
        config.gi_mode = self.mode;
        config.gi_levels = self.sizing.cascade_levels;
        config.gi_brixel_probe_tile = self.sizing.brixel_probe_tile;
        config.gi_brixel_octa_res = self.sizing.brixel_octa_res;
    }

    pub fn debug_snapshot(&self, frame: u64, switches_total: u64) -> GiDebugSnapshot {
        GiDebugSnapshot {
            frame,
            mode: self.mode,
            tier: self.tier,
            preference: self.preference,
            est_ms: self.cost.est_ms,
            relative_units: self.cost.relative_units,
            memory_mb: self.cost.memory_mb,
            pass_count: self.cost.pass_count,
            downgrades: self.downgrades.clone(),
            over_budget: self.over_budget,
            from_override: self.from_override,
            switches_total,
            measured_ms: None,
            cost_source: "planning_estimate",
        }
    }
}

/// Select the GI mode for a request on a device for a scene.
///
/// Cap order (each recorded): project switches and device support
/// first (hard caps), then the VRAM gate, then the frame budget
/// (soft cap, skipped for a user override). Downgrading walks the
/// ladder down one rung at a time; dropping SSGI from a combined
/// mode lands on the same world tier, dropping world GI lands on
/// SSGI if allowed, else screen-space gather. `Low` always runs:
/// selection never fails and never returns "no GI" — turning GI
/// off entirely is `FrameConfig::gi = false`, a project decision
/// outside the ladder.
pub fn select_gi_tier(
    request: &GiTierRequest,
    caps: &GiDeviceCaps,
    scene: &GiSceneSize,
) -> GiSelection {
    select_gi_tier_with_cost_ms(request, caps, scene, &|mode| {
        estimate_gi_cost(mode, scene).est_ms
    })
}

/// [`select_gi_tier`] with a caller-supplied millisecond cost
/// per mode — the measured/calibrated path
/// (`crate::gi_cost::select_gi_tier_measured`). Cap order,
/// downgrade recording and override semantics are identical;
/// only the budget comparison's numbers change. Non-finite or
/// negative costs are treated as zero (a broken cost source
/// must not force Low), and `GiSelection::cost` still carries
/// the planning estimate so the two stay comparable.
pub fn select_gi_tier_with_cost_ms(
    request: &GiTierRequest,
    caps: &GiDeviceCaps,
    scene: &GiSceneSize,
    cost_ms: &dyn Fn(GiMode) -> f32,
) -> GiSelection {
    let cost_of = |mode: GiMode| {
        let value = cost_ms(mode);
        if value.is_finite() && value > 0.0 {
            value
        } else {
            0.0
        }
    };
    let mut downgrades = Vec::new();
    let from_override = request.user_override.is_some();
    let mut mode = match request.user_override {
        Some(m) => m,
        None => request.desired_tier.mode(request.preference),
    };

    // Hard caps: project switches + device support.
    if mode.uses_world_gi() && !request.allow_world_gi {
        downgrades.push(GiDowngradeReason::WorldGiDisabled);
        mode = if request.allow_ssgi {
            GiMode::Ssgi
        } else {
            GiMode::ScreenSpace
        };
    }
    if mode.uses_world_gi() && !caps.world_gi_supported {
        downgrades.push(GiDowngradeReason::WorldGiUnsupported);
        mode = if request.allow_ssgi {
            GiMode::Ssgi
        } else {
            GiMode::ScreenSpace
        };
    }
    if mode.uses_ssgi() && !request.allow_ssgi {
        downgrades.push(GiDowngradeReason::SsgiDisabled);
        mode = match mode {
            GiMode::CascadeSsgi => GiMode::Cascade,
            GiMode::BrixelSsgi => GiMode::Brixel,
            _ => GiMode::ScreenSpace,
        };
    }

    // VRAM gate: walk down until the rung fits. Unknown VRAM (0)
    // fits only Low, by design.
    while mode.tier() != GiTier::Low && caps.vram_mb < mode.tier().min_vram_mb() {
        if !downgrades.contains(&GiDowngradeReason::VramGate) {
            downgrades.push(GiDowngradeReason::VramGate);
        }
        mode = mode.tier().stepped_down().mode(request.preference);
        if mode.uses_ssgi() && !request.allow_ssgi {
            mode = GiMode::ScreenSpace;
        }
        if mode.uses_world_gi() && (!request.allow_world_gi || !caps.world_gi_supported) {
            mode = if request.allow_ssgi {
                GiMode::Ssgi
            } else {
                GiMode::ScreenSpace
            };
        }
    }

    // Budget (soft cap). A user override is honoured and flagged.
    let mut over_budget = false;
    let budget = match request.budget_ms {
        Some(b) if b.is_finite() && b > 0.0 => Some(b),
        Some(_) => {
            downgrades.push(GiDowngradeReason::InvalidBudgetIgnored);
            None
        }
        None => None,
    };
    if let Some(budget_ms) = budget {
        if cost_of(mode) > budget_ms {
            if from_override {
                over_budget = true;
            } else {
                downgrades.push(GiDowngradeReason::OverBudget);
                while mode.tier() != GiTier::Low && cost_of(mode) > budget_ms {
                    mode = mode.tier().stepped_down().mode(request.preference);
                    if mode.uses_ssgi() && !request.allow_ssgi {
                        mode = GiMode::ScreenSpace;
                    }
                    if mode.uses_world_gi() && (!request.allow_world_gi || !caps.world_gi_supported)
                    {
                        mode = if request.allow_ssgi {
                            GiMode::Ssgi
                        } else {
                            GiMode::ScreenSpace
                        };
                    }
                }
            }
        }
    }

    let tier = mode.tier();
    GiSelection {
        mode,
        tier,
        preference: request.preference,
        sizing: sizing_for(tier, caps),
        cost: estimate_gi_cost(mode, scene),
        downgrades,
        over_budget,
        from_override,
    }
}

/// A tier switch taking effect at a frame boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GiSwitchEvent {
    pub from: GiMode,
    pub to: GiMode,
    pub reason: GiSwitchReason,
    /// Frame index at which the switch applies (the poll frame).
    pub frame: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GiSwitchReason {
    /// Sustained over-budget frame times.
    DemotedOverBudget,
    /// Sustained headroom; earned the next rung up.
    PromotedHeadroom,
    /// User/project setting change, forced at next boundary.
    Forced,
}

impl GiSwitchReason {
    pub fn name(self) -> &'static str {
        match self {
            GiSwitchReason::DemotedOverBudget => "demoted_over_budget",
            GiSwitchReason::PromotedHeadroom => "promoted_headroom",
            GiSwitchReason::Forced => "forced",
        }
    }
}

/// Runtime switcher tuning. Defaults mirror the scalability
/// controller's asymmetry: demote after 45 over-budget frames,
/// promote only after 600 frames under 70% of budget, 180-frame
/// minimum dwell after every switch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GiSwitcherConfig {
    pub budget_ms: f32,
    pub demote_after_frames: u32,
    pub promote_after_frames: u32,
    /// Headroom fraction: frame time below `budget * this` counts
    /// toward promotion. Clamped to (0, 1).
    pub promote_headroom: f32,
    pub min_dwell_frames: u32,
    /// GI-segment budget in milliseconds, checked against the
    /// measured GI cost fed to
    /// [`GiTierSwitcher::observe_frame_measured`] (and against
    /// predicted costs for promotion). `None` = frame budget
    /// only, the original behaviour. Non-finite/non-positive
    /// values sanitise to `None`.
    pub gi_budget_ms: Option<f32>,
    /// Hard bounds; a pinned tier is respected.
    pub min_tier: GiTier,
    pub max_tier: GiTier,
}

impl Default for GiSwitcherConfig {
    fn default() -> Self {
        Self {
            budget_ms: 16.67,
            demote_after_frames: 45,
            promote_after_frames: 600,
            promote_headroom: 0.7,
            min_dwell_frames: 180,
            gi_budget_ms: None,
            min_tier: GiTier::Low,
            max_tier: GiTier::Ultra,
        }
    }
}

/// Stateful runtime tier switcher.
///
/// Feed one measured frame time per frame via
/// [`GiTierSwitcher::observe_frame`], then call
/// [`GiTierSwitcher::poll_switch`] at the frame boundary; a
/// returned event is the caller's cue to rebuild the frame graph
/// with the new mode. Switches never apply mid-frame, never
/// oscillate faster than the dwell, and never cross the hard
/// bounds. Non-finite/negative frame samples are rejected and
/// counted, not averaged in.
///
/// Measured GI costs refine both directions when a GI budget
/// is configured: a GI segment over its own budget demotes
/// even when the whole frame fits (the rest of the frame is
/// not GI's to spend), and promotion into a rung whose
/// predicted measured cost exceeds the GI budget is blocked
/// until the prediction or the budget changes — headroom
/// alone no longer promotes into a known-expensive tier.
#[derive(Debug, Clone)]
pub struct GiTierSwitcher {
    config: GiSwitcherConfig,
    preference: WorldGiPreference,
    current: GiMode,
    pending: Option<(GiMode, GiSwitchReason)>,
    frame: u64,
    frames_since_switch: u64,
    over_streak: u32,
    headroom_streak: u32,
    switches_total: u64,
    rejected_samples: u64,
    /// Predicted measured cost per mode (see
    /// `GiTierSwitcher::set_predicted_cost`).
    predicted_ms: [Option<f32>; 6],
    last_gi_ms: Option<f32>,
}

impl GiTierSwitcher {
    pub fn new(initial: GiMode, preference: WorldGiPreference, config: GiSwitcherConfig) -> Self {
        let mut config = config;
        if !config.budget_ms.is_finite() || config.budget_ms <= 0.0 {
            config.budget_ms = GiSwitcherConfig::default().budget_ms;
        }
        config.promote_headroom = if config.promote_headroom.is_finite() {
            config.promote_headroom.clamp(0.05, 0.99)
        } else {
            0.7
        };
        if let Some(gi_budget) = config.gi_budget_ms {
            if !gi_budget.is_finite() || gi_budget <= 0.0 {
                config.gi_budget_ms = None;
            }
        }
        if config.min_tier > config.max_tier {
            std::mem::swap(&mut config.min_tier, &mut config.max_tier);
        }
        // Start inside the bounds.
        let tier = initial.tier().clamp(config.min_tier, config.max_tier);
        Self {
            config,
            preference,
            current: tier.mode(preference),
            pending: None,
            frame: 0,
            frames_since_switch: u64::MAX / 2,
            over_streak: 0,
            headroom_streak: 0,
            switches_total: 0,
            rejected_samples: 0,
            predicted_ms: [None; 6],
            last_gi_ms: None,
        }
    }

    /// Record the predicted measured cost of a mode at the
    /// current scene (from a `crate::gi_cost` table). Invalid
    /// values clear the prediction instead of gating on noise.
    pub fn set_predicted_cost(&mut self, mode: GiMode, predicted_ms: Option<f32>) {
        self.predicted_ms[mode.index()] = predicted_ms.filter(|v| v.is_finite() && *v > 0.0);
    }

    pub fn predicted_cost(&self, mode: GiMode) -> Option<f32> {
        self.predicted_ms[mode.index()]
    }

    /// Set/clear the GI-segment budget at runtime (settings
    /// change). Invalid values clear it.
    pub fn set_gi_budget_ms(&mut self, gi_budget_ms: Option<f32>) {
        self.config.gi_budget_ms = gi_budget_ms.filter(|v| v.is_finite() && *v > 0.0);
    }

    pub fn gi_budget_ms(&self) -> Option<f32> {
        self.config.gi_budget_ms
    }

    /// Last measured GI-segment cost fed to the switcher.
    pub fn last_gi_ms(&self) -> Option<f32> {
        self.last_gi_ms
    }

    pub fn current(&self) -> GiMode {
        self.current
    }

    pub fn switches_total(&self) -> u64 {
        self.switches_total
    }

    pub fn rejected_samples(&self) -> u64 {
        self.rejected_samples
    }

    /// Force a mode at the next frame boundary (settings change).
    /// Still bounded by the hard tier bounds; forcing the current
    /// mode is a no-op. A forced switch resets the streaks and
    /// the dwell clock, like any switch.
    pub fn force(&mut self, mode: GiMode) {
        let tier = mode
            .tier()
            .clamp(self.config.min_tier, self.config.max_tier);
        let target = tier.mode(self.preference);
        if target != self.current {
            self.pending = Some((target, GiSwitchReason::Forced));
        }
    }

    /// Record one measured frame time (milliseconds).
    pub fn observe_frame(&mut self, frame_ms: f32) {
        self.observe_frame_measured(frame_ms, None);
    }

    /// Record one frame with its measured GI-segment cost
    /// (GPU timestamp delta, milliseconds) when available.
    ///
    /// With a GI budget configured, the effective GI cost is
    /// the measured sample, or the current mode's prediction
    /// when no sample arrived this frame. Over-budget GI
    /// counts toward demotion exactly like an over-budget
    /// frame; headroom requires both the frame and the GI
    /// segment under their headroom fractions, and promotion
    /// additionally requires the next rung's predicted cost
    /// to fit the GI budget when a prediction is known.
    /// A non-finite/negative GI sample is rejected (counted)
    /// and treated as missing, never as zero cost.
    pub fn observe_frame_measured(&mut self, frame_ms: f32, gi_ms: Option<f32>) {
        self.frame += 1;
        self.frames_since_switch = self.frames_since_switch.saturating_add(1);
        if !frame_ms.is_finite() || frame_ms < 0.0 {
            self.rejected_samples += 1;
            return;
        }
        let gi_ms = match gi_ms {
            Some(value) if value.is_finite() && value >= 0.0 => {
                self.last_gi_ms = Some(value);
                Some(value)
            }
            Some(_) => {
                self.rejected_samples += 1;
                None
            }
            None => None,
        };
        if self.pending.is_some() {
            return; // one switch at a time; streaks restart after it
        }
        let gi_budget = self.config.gi_budget_ms;
        let effective_gi = gi_ms.or_else(|| self.predicted_cost(self.current));
        let gi_over = match (gi_budget, effective_gi) {
            (Some(budget), Some(cost)) => cost > budget,
            _ => false,
        };
        let gi_headroom = match (gi_budget, effective_gi) {
            (Some(budget), Some(cost)) => cost < budget * self.config.promote_headroom,
            _ => true,
        };
        // Promotion gate: never promote into a rung whose
        // predicted measured cost already exceeds the GI
        // budget. Unknown prediction = no gate (frame-time
        // headroom decides, as before measured costs existed).
        let next_mode = self.current.tier().stepped_up().mode(self.preference);
        let promotion_blocked = match (gi_budget, self.predicted_cost(next_mode)) {
            (Some(budget), Some(predicted)) => predicted > budget,
            _ => false,
        };
        if frame_ms > self.config.budget_ms || gi_over {
            self.over_streak += 1;
            self.headroom_streak = 0;
        } else if frame_ms < self.config.budget_ms * self.config.promote_headroom
            && gi_headroom
            && !promotion_blocked
        {
            self.headroom_streak += 1;
            self.over_streak = 0;
        } else {
            self.over_streak = 0;
            self.headroom_streak = 0;
        }

        let dwell_ok = self.frames_since_switch >= self.config.min_dwell_frames as u64;
        if !dwell_ok {
            return;
        }
        let tier = self.current.tier();
        if self.over_streak >= self.config.demote_after_frames.max(1) && tier > self.config.min_tier
        {
            self.pending = Some((
                tier.stepped_down().mode(self.preference),
                GiSwitchReason::DemotedOverBudget,
            ));
        } else if self.headroom_streak >= self.config.promote_after_frames.max(1)
            && tier < self.config.max_tier
        {
            self.pending = Some((
                tier.stepped_up().mode(self.preference),
                GiSwitchReason::PromotedHeadroom,
            ));
        }
    }

    /// Take a pending switch at a frame boundary, if any. This is
    /// the only place `current` changes.
    pub fn poll_switch(&mut self) -> Option<GiSwitchEvent> {
        let (to, reason) = self.pending.take()?;
        let event = GiSwitchEvent {
            from: self.current,
            to,
            reason,
            frame: self.frame,
        };
        self.current = to;
        self.switches_total += 1;
        self.frames_since_switch = 0;
        self.over_streak = 0;
        self.headroom_streak = 0;
        Some(event)
    }
}

/// Debug-overlay/log snapshot. The [`Self::to_debug_line`] format
/// is a contract: `gi frame=N mode=NAME tier=NAME pref=NAME
/// est_ms=F units=F mem_mb=F passes=N over_budget=B override=B
/// switches=N downgrades=a,b|- measured_ms=F|- cost_source=NAME`.
/// Keys and mode/tier/reason names are stable; new keys may
/// only be appended (`measured_ms`/`cost_source` were appended
/// when measured costs landed).
#[derive(Debug, Clone, PartialEq)]
pub struct GiDebugSnapshot {
    pub frame: u64,
    pub mode: GiMode,
    pub tier: GiTier,
    pub preference: WorldGiPreference,
    pub est_ms: f32,
    pub relative_units: f32,
    pub memory_mb: f32,
    pub pass_count: u32,
    pub downgrades: Vec<GiDowngradeReason>,
    pub over_budget: bool,
    pub from_override: bool,
    pub switches_total: u64,
    /// Measured/calibrated GI cost when a measured table fed
    /// the selection; `None` for planning-estimate selection.
    pub measured_ms: Option<f32>,
    /// `measured` / `calibrated` / `planning_estimate`
    /// (`crate::gi_cost::GiCostSource::name`).
    pub cost_source: &'static str,
}

impl GiDebugSnapshot {
    /// Attach a measured/calibrated cost (builder style, so
    /// existing snapshot construction keeps working).
    pub fn with_measured(mut self, measured_ms: f32, cost_source: &'static str) -> Self {
        self.measured_ms = if measured_ms.is_finite() && measured_ms >= 0.0 {
            Some(measured_ms)
        } else {
            None
        };
        self.cost_source = cost_source;
        self
    }

    pub fn to_debug_line(&self) -> String {
        let downgrades = if self.downgrades.is_empty() {
            "-".to_string()
        } else {
            self.downgrades
                .iter()
                .map(|r| r.name())
                .collect::<Vec<_>>()
                .join(",")
        };
        format!(
            "gi frame={} mode={} tier={} pref={} est_ms={:.3} units={:.3} mem_mb={:.2} passes={} over_budget={} override={} switches={} downgrades={} measured_ms={} cost_source={}",
            self.frame,
            self.mode.name(),
            self.tier.name(),
            self.preference.name(),
            self.est_ms,
            self.relative_units,
            self.memory_mb,
            self.pass_count,
            self.over_budget,
            self.from_override,
            self.switches_total,
            downgrades,
            match self.measured_ms {
                Some(value) => format!("{value:.3}"),
                None => "-".to_string(),
            },
            self.cost_source,
        )
    }
}
