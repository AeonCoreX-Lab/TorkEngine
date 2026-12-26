//! Haptics envelopes: rumble curves and adaptive-trigger profiles.
//!
//! Rumble is authored as keyframe curves over time (low-frequency
//! and high-frequency motor strengths, each in `[0, 1]`) and sampled
//! deterministically — the caller supplies elapsed time, so playback
//! is testable and replayable. [`HapticPlayer`] mixes overlapping
//! curves by taking the per-motor maximum (motors cannot sum past
//! full strength; max keeps the strongest authored hit intact).
//!
//! Adaptive triggers (DualSense-style) are modelled as resistance
//! profiles over trigger pull position `[0, 1]`, with the standard
//! mode shapes — feedback, weapon, vibration — as data the platform
//! layer translates to device calls. No device is touched here.

/// One rumble keyframe.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RumbleKeyframe {
    /// Seconds from curve start.
    pub time: f32,
    /// Low-frequency (heavy) motor strength in `[0, 1]`.
    pub low: f32,
    /// High-frequency (light) motor strength in `[0, 1]`.
    pub high: f32,
}

/// Sampled motor strengths.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RumbleSample {
    pub low: f32,
    pub high: f32,
}

impl RumbleSample {
    pub const SILENT: RumbleSample = RumbleSample {
        low: 0.0,
        high: 0.0,
    };

    /// Per-motor maximum of two samples (the mixer rule).
    pub fn max(self, other: RumbleSample) -> RumbleSample {
        RumbleSample {
            low: self.low.max(other.low),
            high: self.high.max(other.high),
        }
    }

    pub fn is_silent(&self) -> bool {
        self.low <= 0.0 && self.high <= 0.0
    }
}

fn clamp01(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Piecewise-linear rumble envelope.
#[derive(Debug, Clone, PartialEq)]
pub struct RumbleCurve {
    keyframes: Vec<RumbleKeyframe>,
    looping: bool,
}

impl RumbleCurve {
    /// Build from keyframes: sorted by time, strengths clamped to
    /// `[0, 1]`, non-finite times dropped. An empty curve is valid
    /// and always silent.
    pub fn new(mut keyframes: Vec<RumbleKeyframe>, looping: bool) -> RumbleCurve {
        keyframes.retain(|k| k.time.is_finite());
        for k in &mut keyframes {
            k.time = k.time.max(0.0);
            k.low = clamp01(k.low);
            k.high = clamp01(k.high);
        }
        keyframes.sort_by(|a, b| a.time.partial_cmp(&b.time).unwrap());
        RumbleCurve {
            keyframes,
            looping,
        }
    }

    /// Simple attack-decay pulse: silence, peak at `attack` seconds,
    /// back to silence at `attack + decay`.
    pub fn pulse(low: f32, high: f32, attack: f32, decay: f32) -> RumbleCurve {
        let attack = if attack.is_finite() { attack.max(0.0) } else { 0.0 };
        let decay = if decay.is_finite() { decay.max(0.0) } else { 0.0 };
        RumbleCurve::new(
            vec![
                RumbleKeyframe {
                    time: 0.0,
                    low: 0.0,
                    high: 0.0,
                },
                RumbleKeyframe {
                    time: attack,
                    low,
                    high,
                },
                RumbleKeyframe {
                    time: attack + decay,
                    low: 0.0,
                    high: 0.0,
                },
            ],
            false,
        )
    }

    pub fn is_looping(&self) -> bool {
        self.looping
    }

    /// Curve length in seconds (last keyframe time; 0 when empty).
    pub fn duration(&self) -> f32 {
        self.keyframes.last().map_or(0.0, |k| k.time)
    }

    /// Sample at `time` seconds. Before the first keyframe the
    /// first value holds; after the last, non-looping curves are
    /// silent and looping curves wrap. Non-finite/negative time is
    /// treated as 0.
    pub fn sample(&self, time: f32) -> RumbleSample {
        if self.keyframes.is_empty() {
            return RumbleSample::SILENT;
        }
        let mut t = if time.is_finite() { time.max(0.0) } else { 0.0 };
        let duration = self.duration();
        if t > duration {
            if self.looping && duration > 0.0 {
                t %= duration;
            } else {
                return RumbleSample::SILENT;
            }
        }
        let first = self.keyframes[0];
        if t < first.time {
            return RumbleSample {
                low: first.low,
                high: first.high,
            };
        }
        for pair in self.keyframes.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if t <= b.time {
                let span = b.time - a.time;
                let f = if span > 0.0 { (t - a.time) / span } else { 1.0 };
                return RumbleSample {
                    low: a.low + (b.low - a.low) * f,
                    high: a.high + (b.high - a.high) * f,
                };
            }
        }
        let last = self.keyframes[self.keyframes.len() - 1];
        RumbleSample {
            low: last.low,
            high: last.high,
        }
    }
}

struct Playing {
    curve: RumbleCurve,
    started_at: f32,
    gain: f32,
}

/// Mixer for overlapping rumble curves. Times are caller-supplied
/// seconds on any monotonic clock.
#[derive(Default)]
pub struct HapticPlayer {
    playing: Vec<Playing>,
}

impl HapticPlayer {
    pub fn new() -> HapticPlayer {
        HapticPlayer::default()
    }

    /// Start a curve at `now` with a gain multiplier in `[0, 1]`
    /// (clamped). Returns a handle (index) for [`HapticPlayer::stop`].
    pub fn play(&mut self, curve: RumbleCurve, now: f32, gain: f32) -> usize {
        self.playing.push(Playing {
            curve,
            started_at: if now.is_finite() { now } else { 0.0 },
            gain: clamp01(gain),
        });
        self.playing.len() - 1
    }

    /// Stop the curve with this handle, if it is still tracked.
    pub fn stop(&mut self, handle: usize) {
        if handle < self.playing.len() {
            self.playing.remove(handle);
        }
    }

    pub fn stop_all(&mut self) {
        self.playing.clear();
    }

    pub fn active_count(&self) -> usize {
        self.playing.len()
    }

    /// Mixed motor strengths at `now`; finished non-looping curves
    /// are pruned. Per-motor maximum across active curves.
    pub fn sample(&mut self, now: f32) -> RumbleSample {
        let now = if now.is_finite() { now } else { 0.0 };
        let mut out = RumbleSample::SILENT;
        self.playing.retain(|p| {
            let elapsed = now - p.started_at;
            p.curve.is_looping() || elapsed <= p.curve.duration()
        });
        for p in &self.playing {
            let s = p.curve.sample(now - p.started_at);
            out = out.max(RumbleSample {
                low: s.low * p.gain,
                high: s.high * p.gain,
            });
        }
        out
    }
}

/// Adaptive-trigger mode shapes, as data for the platform layer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TriggerMode {
    /// No resistance.
    Off,
    /// Constant resistance from `position` to full pull.
    Feedback { position: f32, strength: f32 },
    /// Resistance wall between `start` and `end`, then free —
    /// the bow/gun-trigger break.
    Weapon { start: f32, end: f32, strength: f32 },
    /// Vibration from `position` onward.
    Vibration {
        position: f32,
        amplitude: f32,
        frequency_hz: f32,
    },
}

/// Resistance profile over trigger pull `[0, 1]`: piecewise-linear
/// points `(position, resistance)`, plus the mode it came from.
#[derive(Debug, Clone, PartialEq)]
pub struct TriggerProfile {
    pub mode: TriggerMode,
    points: Vec<(f32, f32)>,
}

impl TriggerProfile {
    /// Build from a mode, validating and clamping every parameter
    /// into range. Weapon start/end are ordered.
    pub fn from_mode(mode: TriggerMode) -> TriggerProfile {
        let points = match mode {
            TriggerMode::Off => vec![(0.0, 0.0), (1.0, 0.0)],
            TriggerMode::Feedback { position, strength } => {
                let p = clamp01(position);
                let s = clamp01(strength);
                vec![(0.0, 0.0), (p, 0.0), (p, s), (1.0, s)]
            }
            TriggerMode::Weapon {
                start,
                end,
                strength,
            } => {
                let a = clamp01(start.min(end));
                let b = clamp01(start.max(end));
                let s = clamp01(strength);
                vec![(0.0, 0.0), (a, 0.0), (a, s), (b, s), (b, 0.0), (1.0, 0.0)]
            }
            TriggerMode::Vibration {
                position,
                amplitude,
                ..
            } => {
                // The profile carries the mean resistance; the
                // platform layer adds the oscillation from the mode.
                let p = clamp01(position);
                let a = clamp01(amplitude);
                vec![(0.0, 0.0), (p, 0.0), (p, a), (1.0, a)]
            }
        };
        TriggerProfile { mode, points }
    }

    /// Custom piecewise-linear profile. Points are sorted and
    /// clamped; an empty point list means no resistance.
    pub fn custom(mut points: Vec<(f32, f32)>) -> TriggerProfile {
        points.retain(|(p, r)| p.is_finite() && r.is_finite());
        for (p, r) in &mut points {
            *p = clamp01(*p);
            *r = clamp01(*r);
        }
        points.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        TriggerProfile {
            mode: TriggerMode::Off,
            points,
        }
    }

    /// Resistance at pull `position` in `[0, 1]` (clamped).
    /// Duplicate-position points form a step: the later value wins
    /// at and after the step.
    pub fn resistance_at(&self, position: f32) -> f32 {
        if self.points.is_empty() {
            return 0.0;
        }
        let p = clamp01(position);
        let mut prev = self.points[0];
        if p < prev.0 {
            return prev.1;
        }
        for &point in &self.points[1..] {
            if p < point.0 {
                let span = point.0 - prev.0;
                if span <= 0.0 {
                    return point.1;
                }
                let f = (p - prev.0) / span;
                return prev.1 + (point.1 - prev.1) * f;
            }
            prev = point;
        }
        prev.1
    }
}
