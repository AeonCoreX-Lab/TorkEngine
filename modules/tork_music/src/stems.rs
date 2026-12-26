//! Layered stems with intensity-driven mixing: each stem (drums,
//! bass, strings, choir...) fades in over an intensity range, with
//! smooth gain ramps so layers never click or jump.

#[derive(Clone, Debug)]
pub struct Stem {
    pub name: &'static str,
    /// Intensity range over which this stem fades in.
    pub fade_in_start: f32,
    pub fade_in_end: f32,
    /// Peak gain when fully in.
    pub max_gain: f32,
    /// Current smoothed gain.
    pub gain: f32,
    /// Whether the stem loops with the transport (vs one-shot).
    pub looping: bool,
}

impl Stem {
    pub fn new(name: &'static str, fade_in_start: f32, fade_in_end: f32, max_gain: f32) -> Self {
        Self {
            name,
            fade_in_start,
            fade_in_end: fade_in_end.max(fade_in_start + 0.001),
            max_gain,
            gain: 0.0,
            looping: true,
        }
    }

    /// Target gain for a given intensity in [0,1] (smoothstep ramp).
    pub fn target_gain(&self, intensity: f32) -> f32 {
        let t = ((intensity - self.fade_in_start) / (self.fade_in_end - self.fade_in_start))
            .clamp(0.0, 1.0);
        let smooth = t * t * (3.0 - 2.0 * t);
        smooth * self.max_gain
    }

    /// Move current gain toward the target at `rate` gain/sec.
    pub fn update(&mut self, intensity: f32, dt: f32, rate: f32) {
        let target = self.target_gain(intensity);
        let step = rate.max(0.0) * dt.max(0.0);
        if self.gain < target {
            self.gain = (self.gain + step).min(target);
        } else {
            self.gain = (self.gain - step).max(target);
        }
    }

    pub fn audible(&self) -> bool {
        self.gain > 0.001
    }
}

/// A set of stems plus the smoothed intensity driving them.
/// Intensity itself is smoothed so gameplay spikes do not yank the
/// mix around; attack is faster than release (combat starts fast,
/// calms down slowly).
#[derive(Clone, Debug)]
pub struct StemMixer {
    pub stems: Vec<Stem>,
    pub intensity: f32,
    pub target_intensity: f32,
    pub attack_rate: f32,  // intensity units per second rising
    pub release_rate: f32, // falling
    pub gain_rate: f32,    // stem gain units per second
}

impl StemMixer {
    pub fn new(stems: Vec<Stem>) -> Self {
        Self {
            stems,
            intensity: 0.0,
            target_intensity: 0.0,
            attack_rate: 0.8,
            release_rate: 0.15,
            gain_rate: 1.5,
        }
    }

    pub fn set_intensity(&mut self, intensity: f32) {
        self.target_intensity = intensity.clamp(0.0, 1.0);
    }

    pub fn update(&mut self, dt: f32) {
        let rate = if self.target_intensity > self.intensity {
            self.attack_rate
        } else {
            self.release_rate
        };
        let step = rate * dt.max(0.0);
        if self.intensity < self.target_intensity {
            self.intensity = (self.intensity + step).min(self.target_intensity);
        } else {
            self.intensity = (self.intensity - step).max(self.target_intensity);
        }
        for stem in &mut self.stems {
            stem.update(self.intensity, dt, self.gain_rate);
        }
    }

    pub fn gains(&self) -> Vec<(&'static str, f32)> {
        self.stems.iter().map(|s| (s.name, s.gain)).collect()
    }

    pub fn audible_stems(&self) -> usize {
        self.stems.iter().filter(|s| s.audible()).count()
    }
}
