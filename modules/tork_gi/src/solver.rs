//! Temporal solver around the 3D cascades: history, hysteresis,
//! multi-bounce feedback and convergence.
//!
//! One [`GiSolver3D::update`] is one frame of GI:
//!
//! 1. Build fresh cascades against the current scene, shading
//!    diffuse hits with the *previous* field's irradiance
//!    (recursive feedback — bounce `n+1` appears one update after
//!    bounce `n`, as in DDGI, Majercik et al. 2019).
//! 2. Blend the fresh field over history with hysteresis
//!    `h` (0.85–0.98 is the DDGI-reported range): stable against
//!    per-frame change, at the cost of lag after lighting moves.
//! 3. Adapt: where the fresh field differs from history by much
//!    more than `change_scale`, hysteresis decays exponentially so
//!    large changes (a light switched on, a wall removed) converge
//!    in a few updates instead of creeping at rate `1 - h` — the
//!    fast-convergence response production DDGI adds (Majercik et
//!    al. 2021). Set `change_scale <= 0` for pure fixed hysteresis.
//!
//! On a static scene this is a contraction when effective
//! reflectance is below 1 (bounce feedback multiplies by albedo,
//! hysteresis by `h`), so repeated updates converge to the
//! multi-bounce fixed point. [`GiSolver3D::solve`] iterates to a
//! tolerance and reports the delta history, which is also the
//! convergence test surface: deltas must shrink geometrically, not
//! merely end small.
//!
//! Own implementation from the published methods; no external code.

use crate::cascade3::{Cascade3Settings, RadianceCascades3D};
use crate::math::Vec3;
use crate::scene3::IntervalScene;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TemporalSettings {
    /// History weight in [0, 0.98]. 0 = no temporal smoothing
    /// (pure per-build field, bounce still iterates via feedback).
    pub hysteresis: f32,
    /// Radiance-change scale for adaptive hysteresis decay.
    /// `<= 0` disables adaptation.
    pub change_scale: f32,
}

impl Default for TemporalSettings {
    fn default() -> Self {
        Self {
            hysteresis: 0.9,
            change_scale: 1.0,
        }
    }
}

/// Per-update diagnostics.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UpdateStats {
    pub frame: u64,
    /// Mean absolute luminance change, fresh vs history, pre-blend.
    pub mean_delta: f32,
    /// Largest single-ray luminance change, pre-blend.
    pub max_delta: f32,
}

/// Result of iterating a static scene to convergence.
#[derive(Clone, Debug, PartialEq)]
pub struct ConvergenceReport {
    pub iterations: usize,
    pub converged: bool,
    pub tolerance: f32,
    /// Mean delta of every iteration, in order.
    pub mean_deltas: Vec<f32>,
    pub final_max_delta: f32,
}

impl ConvergenceReport {
    /// Ratio of last to first mean delta (contraction evidence).
    pub fn contraction_ratio(&self) -> f32 {
        match (self.mean_deltas.first(), self.mean_deltas.last()) {
            (Some(first), Some(last)) if *first > 0.0 => last / first,
            _ => 0.0,
        }
    }
}

/// Stateful GI solver: cascade settings + temporal history.
pub struct GiSolver3D {
    settings: Cascade3Settings,
    temporal: TemporalSettings,
    field: Option<RadianceCascades3D>,
    frame: u64,
}

impl GiSolver3D {
    pub fn new(settings: Cascade3Settings, temporal: TemporalSettings) -> Self {
        Self {
            settings,
            temporal: TemporalSettings {
                hysteresis: temporal.hysteresis.clamp(0.0, 0.98),
                change_scale: temporal.change_scale,
            },
            field: None,
            frame: 0,
        }
    }

    pub fn settings(&self) -> Cascade3Settings {
        self.settings
    }

    pub fn temporal(&self) -> TemporalSettings {
        self.temporal
    }

    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// The current merged field, after at least one update.
    pub fn field(&self) -> Option<&RadianceCascades3D> {
        self.field.as_ref()
    }

    /// Drop history (scene cut, teleport, settings change): the
    /// next update is a fresh first-bounce build with no blending.
    pub fn reset(&mut self) {
        self.field = None;
        self.frame = 0;
    }

    /// Change cascade settings and drop history (probe layout may
    /// no longer match).
    pub fn set_settings(&mut self, settings: Cascade3Settings) {
        self.settings = settings;
        self.reset();
    }

    /// One temporal update against the current scene. The scene's
    /// background should match `settings.background`; the settings
    /// value is what the cascades merge against.
    pub fn update(&mut self, scene: &dyn IntervalScene) -> UpdateStats {
        let mut fresh =
            RadianceCascades3D::build(scene, self.settings, self.field.as_ref());
        let (mean_delta, max_delta) = match &self.field {
            Some(history) => fresh.blend_history(
                history,
                self.temporal.hysteresis,
                self.temporal.change_scale,
            ),
            None => {
                // First frame: delta against black, for reporting.
                let mut sum = 0.0f64;
                let mut max = 0.0f32;
                let mut count = 0usize;
                for level in fresh.levels() {
                    for probe in &level.probes {
                        if !probe.active {
                            continue;
                        }
                        for ray in &probe.rays {
                            let lum = ray.radiance.luminance().abs();
                            sum += lum as f64;
                            max = max.max(lum);
                            count += 1;
                        }
                    }
                }
                (
                    if count > 0 {
                        (sum / count as f64) as f32
                    } else {
                        0.0
                    },
                    max,
                )
            }
        };
        self.field = Some(fresh);
        self.frame += 1;
        UpdateStats {
            frame: self.frame,
            mean_delta,
            max_delta,
        }
    }

    /// Iterate updates on a static scene until the mean delta falls
    /// below `tolerance` or `max_iterations` is hit. Reports every
    /// delta so callers/tests can verify geometric contraction, and
    /// honestly reports `converged: false` when the budget runs out
    /// (e.g. near-unit reflectance, where no contraction exists).
    pub fn solve(
        &mut self,
        scene: &dyn IntervalScene,
        tolerance: f32,
        max_iterations: usize,
    ) -> ConvergenceReport {
        let mut mean_deltas = Vec::new();
        let mut final_max_delta = 0.0f32;
        let mut converged = false;
        for _ in 0..max_iterations.max(1) {
            let stats = self.update(scene);
            mean_deltas.push(stats.mean_delta);
            final_max_delta = stats.max_delta;
            if stats.mean_delta < tolerance {
                converged = true;
                break;
            }
        }
        ConvergenceReport {
            iterations: mean_deltas.len(),
            converged,
            tolerance,
            mean_deltas,
            final_max_delta,
        }
    }

    /// Irradiance at a surface point from the current field
    /// (zero before the first update).
    pub fn sample_irradiance(&self, point: Vec3, normal: Vec3) -> Vec3 {
        self.field
            .as_ref()
            .map_or(Vec3::ZERO, |f| f.sample_irradiance(point, normal))
    }

    /// Directional merged radiance at a point from the current field.
    pub fn sample_radiance(&self, point: Vec3, dir: Vec3) -> Vec3 {
        self.field
            .as_ref()
            .map_or(Vec3::ZERO, |f| f.sample_radiance(point, dir))
    }
}
