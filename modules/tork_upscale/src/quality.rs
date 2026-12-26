//! FSR quality modes and render-size math.
//!
//! The upscale factors are AMD's published FSR 2/3 quality-mode
//! factors (per axis): Native AA renders at display resolution,
//! Quality at 1.5x upscale, Balanced 1.7x, Performance 2.0x and
//! Ultra Performance 3.0x. The render scale handed to Godot's
//! `Viewport.scaling_3d_scale` is the reciprocal.

/// One FSR quality mode. `NativeAa` is temporal anti-aliasing at
/// display resolution (no upscale), the rest trade render pixels
/// for frame time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum QualityMode {
    NativeAa,
    Quality,
    Balanced,
    Performance,
    UltraPerformance,
}

impl QualityMode {
    /// All modes, highest quality first.
    pub const ALL: [QualityMode; 5] = [
        QualityMode::NativeAa,
        QualityMode::Quality,
        QualityMode::Balanced,
        QualityMode::Performance,
        QualityMode::UltraPerformance,
    ];

    /// Per-axis upscale factor: display size / render size.
    pub fn upscale_factor(self) -> f32 {
        match self {
            QualityMode::NativeAa => 1.0,
            QualityMode::Quality => 1.5,
            QualityMode::Balanced => 1.7,
            QualityMode::Performance => 2.0,
            QualityMode::UltraPerformance => 3.0,
        }
    }

    /// Render scale in `(0, 1]`: render size / display size. This is
    /// the value Godot expects in `scaling_3d_scale`.
    pub fn render_scale(self) -> f32 {
        1.0 / self.upscale_factor()
    }

    /// Fraction of display pixels actually shaded.
    pub fn pixel_fraction(self) -> f32 {
        let s = self.render_scale();
        s * s
    }

    /// Render (input) size for a display (output) size, rounded to
    /// the nearest pixel and never below 1x1. Rounding means the
    /// effective scale can differ from `render_scale()` by under a
    /// pixel; the descriptor validation allows that tolerance.
    pub fn render_size(self, display: (u32, u32)) -> (u32, u32) {
        let s = self.render_scale();
        (
            ((display.0 as f32 * s).round() as u32).max(1),
            ((display.1 as f32 * s).round() as u32).max(1),
        )
    }

    /// Stable lowercase name for config files and logs.
    pub fn name(self) -> &'static str {
        match self {
            QualityMode::NativeAa => "native_aa",
            QualityMode::Quality => "quality",
            QualityMode::Balanced => "balanced",
            QualityMode::Performance => "performance",
            QualityMode::UltraPerformance => "ultra_performance",
        }
    }

    /// Parse `name()` output back. Unknown names return `None`
    /// rather than silently falling back to a default mode.
    pub fn from_name(name: &str) -> Option<QualityMode> {
        QualityMode::ALL.into_iter().find(|m| m.name() == name)
    }
}

impl Default for QualityMode {
    /// Quality is the sane shipping default: 44% of display pixels
    /// with the least visible quality loss of the upscale modes.
    fn default() -> Self {
        QualityMode::Quality
    }
}
