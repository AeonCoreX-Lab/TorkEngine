//! Per-tier settings matrix.
//!
//! Every field is monotone across tiers (higher tier = equal or
//! more expensive), which the tests assert; the renderer wiring
//! maps these values onto Godot project settings / RenderingDevice
//! state. FSR mode names mirror `tork_upscale::QualityMode` without
//! depending on that crate.

use crate::tier::QualityTier;

/// Temporal upscaling mode for the tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FsrMode {
    /// Render at display resolution, no upscaling pass.
    Off,
    NativeAa,
    Quality,
    Balanced,
    Performance,
    UltraPerformance,
}

impl FsrMode {
    /// Render scale (render pixels per display pixel, per axis),
    /// matching AMD's published FSR factors.
    pub fn render_scale(&self) -> f32 {
        match self {
            FsrMode::Off | FsrMode::NativeAa => 1.0,
            FsrMode::Quality => 1.0 / 1.5,
            FsrMode::Balanced => 1.0 / 1.7,
            FsrMode::Performance => 0.5,
            FsrMode::UltraPerformance => 1.0 / 3.0,
        }
    }
}

/// Settings for one tier.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TierSettings {
    /// Directional shadow map resolution (square, texels).
    pub shadow_resolution: u32,
    /// Cascade count for directional shadows.
    pub shadow_cascades: u32,
    /// LOD bias: positive values keep higher-detail LODs longer
    /// (Godot `mesh_lod_threshold`-style multiplier; 1.0 = neutral,
    /// below 1 = drop detail sooner).
    pub lod_bias: f32,
    /// FSR mode; lower tiers upscale harder.
    pub fsr_mode: FsrMode,
    /// Texture streaming budget in MiB.
    pub texture_budget_mb: u32,
    /// Anisotropic filtering level (1 = off).
    pub anisotropy: u32,
    /// View distance multiplier relative to the game's authored
    /// distances.
    pub view_distance_scale: f32,
    /// Particle budget multiplier.
    pub particle_scale: f32,
    /// Contact shadows / SSGI style screen-space extras.
    pub screen_space_effects: bool,
}

/// The settings matrix. Values are starting points a game overrides
/// per project; the monotone shape is the contract.
pub fn settings_for(tier: QualityTier) -> TierSettings {
    match tier {
        QualityTier::Low => TierSettings {
            shadow_resolution: 1024,
            shadow_cascades: 2,
            lod_bias: 0.6,
            fsr_mode: FsrMode::Performance,
            texture_budget_mb: 512,
            anisotropy: 2,
            view_distance_scale: 0.6,
            particle_scale: 0.4,
            screen_space_effects: false,
        },
        QualityTier::Medium => TierSettings {
            shadow_resolution: 2048,
            shadow_cascades: 3,
            lod_bias: 0.85,
            fsr_mode: FsrMode::Balanced,
            texture_budget_mb: 1024,
            anisotropy: 4,
            view_distance_scale: 0.85,
            particle_scale: 0.7,
            screen_space_effects: false,
        },
        QualityTier::High => TierSettings {
            shadow_resolution: 2048,
            shadow_cascades: 4,
            lod_bias: 1.0,
            fsr_mode: FsrMode::Quality,
            texture_budget_mb: 2048,
            anisotropy: 8,
            view_distance_scale: 1.0,
            particle_scale: 1.0,
            screen_space_effects: true,
        },
        QualityTier::Ultra => TierSettings {
            shadow_resolution: 4096,
            shadow_cascades: 4,
            lod_bias: 1.3,
            fsr_mode: FsrMode::NativeAa,
            texture_budget_mb: 4096,
            anisotropy: 16,
            view_distance_scale: 1.25,
            particle_scale: 1.5,
            screen_space_effects: true,
        },
    }
}

impl TierSettings {
    /// Rough relative GPU cost estimate (Low = 1.0), from shadow
    /// texels, render scale and texture budget. For budget UIs and
    /// sanity checks, not a performance promise.
    pub fn relative_cost(&self) -> f32 {
        let low = settings_for(QualityTier::Low);
        let shadow = (self.shadow_resolution as f32 / low.shadow_resolution as f32).powi(2)
            * (self.shadow_cascades as f32 / low.shadow_cascades as f32);
        let pixels = (self.fsr_mode.render_scale() / low.fsr_mode.render_scale()).powi(2);
        // Shadow and pixel costs dominate; weight them 1:2.
        (shadow + 2.0 * pixels) / 3.0
    }
}
