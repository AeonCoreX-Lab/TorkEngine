//! Timed interpolation between parameter states — weather transitions
//! (rain rolling in, ground getting wet, wind picking up) are the
//! motivating case, but any preset of typed values works.
//!
//! A [`Transition`] captures start values when it begins, so retargeting
//! mid-transition (dry → storm → drizzle) interpolates from wherever
//! the parameters currently are, never snapping back.

use crate::value::ParamValue;

/// Easing curve applied to transition progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Easing {
    #[default]
    Linear,
    /// Smoothstep `3t² − 2t³`: slow at both ends, like weather.
    SmoothStep,
    EaseIn,
    EaseOut,
}

impl Easing {
    pub fn apply(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Easing::Linear => t,
            Easing::SmoothStep => t * t * (3.0 - 2.0 * t),
            Easing::EaseIn => t * t,
            Easing::EaseOut => 1.0 - (1.0 - t) * (1.0 - t),
        }
    }
}

/// A named set of target values, e.g. a weather preset. Applying a
/// preset only touches the parameters it names; everything else in the
/// collection is left alone.
#[derive(Debug, Clone, PartialEq)]
pub struct Preset {
    pub name: String,
    pub values: Vec<(String, ParamValue)>,
}

impl Preset {
    pub fn new(name: &str, values: Vec<(&str, ParamValue)>) -> Self {
        Self {
            name: name.to_string(),
            values: values.into_iter().map(|(n, v)| (n.to_string(), v)).collect(),
        }
    }
}

/// Built-in weather presets for the conventional global parameters
/// `rain_intensity`, `wind_strength`, `wind_direction` (vec2),
/// `wetness`, `puddle_amount` and `fog_density`. A collection that
/// defines some subset can still use them — unknown names are reported
/// as an error at transition start, so define what you use.
pub fn weather_preset(name: &str) -> Option<Preset> {
    let f = ParamValue::Float;
    let values = match name {
        "dry" => vec![
            ("rain_intensity", f(0.0)),
            ("wind_strength", f(0.2)),
            ("wind_direction", ParamValue::Vec2([1.0, 0.0])),
            ("wetness", f(0.0)),
            ("puddle_amount", f(0.0)),
            ("fog_density", f(0.001)),
        ],
        "drizzle" => vec![
            ("rain_intensity", f(0.25)),
            ("wind_strength", f(0.35)),
            ("wind_direction", ParamValue::Vec2([0.9, 0.2])),
            ("wetness", f(0.4)),
            ("puddle_amount", f(0.15)),
            ("fog_density", f(0.004)),
        ],
        "rain" => vec![
            ("rain_intensity", f(0.7)),
            ("wind_strength", f(0.6)),
            ("wind_direction", ParamValue::Vec2([0.8, 0.35])),
            ("wetness", f(0.85)),
            ("puddle_amount", f(0.6)),
            ("fog_density", f(0.008)),
        ],
        "storm" => vec![
            ("rain_intensity", f(1.0)),
            ("wind_strength", f(1.0)),
            ("wind_direction", ParamValue::Vec2([0.6, 0.6])),
            ("wetness", f(1.0)),
            ("puddle_amount", f(1.0)),
            ("fog_density", f(0.015)),
        ],
        _ => return None,
    };
    Some(Preset::new(name, values))
}

/// Names of the built-in weather presets, mildest first.
pub const WEATHER_PRESETS: [&str; 4] = ["dry", "drizzle", "rain", "storm"];

/// An in-progress interpolation. Owned by a collection; advanced with
/// `update(dt)`.
#[derive(Debug, Clone, PartialEq)]
pub struct Transition {
    pub(crate) from: Vec<(String, ParamValue)>,
    pub(crate) to: Vec<(String, ParamValue)>,
    pub duration_secs: f32,
    pub elapsed_secs: f32,
    pub easing: Easing,
}

impl Transition {
    /// Raw progress `0.0..=1.0` before easing.
    pub fn progress(&self) -> f32 {
        if self.duration_secs <= 0.0 {
            1.0
        } else {
            (self.elapsed_secs / self.duration_secs).clamp(0.0, 1.0)
        }
    }
    /// Eased progress actually applied to values.
    pub fn eased_progress(&self) -> f32 {
        self.easing.apply(self.progress())
    }
    pub fn is_finished(&self) -> bool {
        self.progress() >= 1.0
    }
    /// Parameter names this transition is driving.
    pub fn driven_parameters(&self) -> Vec<&str> {
        self.to.iter().map(|(n, _)| n.as_str()).collect()
    }
}
