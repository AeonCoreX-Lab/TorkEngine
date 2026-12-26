//! Game-speed assist: slow the game down (accessibility,
//! practice) or speed it up, with smooth ramping.
//!
//! The assist owns a time scale in `[MIN_SCALE, MAX_SCALE]`.
//! Gameplay multiplies its delta time by [`GameSpeedAssist::scale`];
//! changing the target ramps the scale at a bounded rate so the
//! game eases into slow motion instead of snapping. UI and audio
//! typically stay unscaled — that routing is the caller's choice,
//! documented here because scaling everything is the classic bug.

/// Slowest allowed scale (quarter speed).
pub const MIN_SCALE: f32 = 0.25;
/// Fastest allowed scale.
pub const MAX_SCALE: f32 = 2.0;

/// Named speed presets for settings menus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeedPreset {
    Quarter,
    Half,
    ThreeQuarter,
    Normal,
    Fast,
}

impl SpeedPreset {
    pub fn scale(&self) -> f32 {
        match self {
            SpeedPreset::Quarter => 0.25,
            SpeedPreset::Half => 0.5,
            SpeedPreset::ThreeQuarter => 0.75,
            SpeedPreset::Normal => 1.0,
            SpeedPreset::Fast => 1.5,
        }
    }
}

/// Stateful game-speed controller.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GameSpeedAssist {
    current: f32,
    target: f32,
    /// Scale units per real second while ramping.
    ramp_rate: f32,
    enabled: bool,
}

impl Default for GameSpeedAssist {
    fn default() -> Self {
        GameSpeedAssist::new()
    }
}

impl GameSpeedAssist {
    /// Normal speed, ramp of 2 scale-units/second (full slow-mo in
    /// ~0.4s), assist enabled.
    pub fn new() -> GameSpeedAssist {
        GameSpeedAssist {
            current: 1.0,
            target: 1.0,
            ramp_rate: 2.0,
            enabled: true,
        }
    }

    fn clamp_scale(scale: f32) -> f32 {
        if scale.is_finite() {
            scale.clamp(MIN_SCALE, MAX_SCALE)
        } else {
            1.0
        }
    }

    /// Set the target scale (clamped); [`GameSpeedAssist::update`]
    /// ramps toward it.
    pub fn set_target(&mut self, scale: f32) {
        self.target = Self::clamp_scale(scale);
    }

    pub fn set_preset(&mut self, preset: SpeedPreset) {
        self.set_target(preset.scale());
    }

    /// Jump straight to a scale with no ramp (scene loads, tests).
    pub fn snap_to(&mut self, scale: f32) {
        self.target = Self::clamp_scale(scale);
        self.current = self.target;
    }

    /// Ramp rate in scale-units per second; clamped to `[0.1, 10]`.
    pub fn set_ramp_rate(&mut self, rate: f32) {
        self.ramp_rate = if rate.is_finite() {
            rate.clamp(0.1, 10.0)
        } else {
            2.0
        };
    }

    /// Master toggle: disabled assist always reports scale 1.0,
    /// whatever the target (settings "assist off" must win).
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Advance the ramp by `real_dt` seconds of real time.
    /// Non-finite/negative dt is ignored.
    pub fn update(&mut self, real_dt: f32) {
        if !real_dt.is_finite() || real_dt <= 0.0 {
            return;
        }
        let max_step = self.ramp_rate * real_dt;
        let delta = self.target - self.current;
        if delta.abs() <= max_step {
            self.current = self.target;
        } else {
            self.current += max_step * delta.signum();
        }
    }

    /// Current effective scale (1.0 while disabled).
    pub fn scale(&self) -> f32 {
        if self.enabled {
            self.current
        } else {
            1.0
        }
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    /// True when the ramp has reached the target.
    pub fn is_settled(&self) -> bool {
        (self.current - self.target).abs() < 1e-6
    }

    /// Scale a gameplay delta time.
    pub fn scaled_dt(&self, real_dt: f32) -> f32 {
        if real_dt.is_finite() {
            real_dt * self.scale()
        } else {
            0.0
        }
    }

    /// How much longer an input window becomes at this scale: a
    /// 6-frame buffer at half speed covers 12 real frames. For
    /// keeping input leniency constant in real time.
    pub fn input_window_frames(&self, base_frames: u32) -> u32 {
        let scale = self.scale();
        if scale >= 1.0 {
            base_frames
        } else {
            ((base_frames as f32) / scale).ceil() as u32
        }
    }
}
