//! Filmic tone mapping and automatic exposure (eye adaptation).
//!
//! Design notes (public documentation study, own implementation):
//! modern pipelines separate three things that are often tangled —
//! HDR scene luminance, an exposure value chosen from the frame's
//! luminance distribution, and a filmic curve that rolls highlights
//! off instead of clipping them to white. Keeping them separate is
//! what stops bright foliage and pale stone from blowing out while
//! shadowed areas stay readable.
//!
//! This module is the CPU reference: a renderer feeds it a
//! luminance histogram (built on GPU or from a downsampled readback)
//! and applies the returned exposure multiplier + curve in its
//! final pass. No clock, no device access; time is fed in.

/// ACES filmic approximation (Krzysztof Narkowicz's published fit
/// of the ACES curve). Input is linear HDR, output is display
/// range `[0, 1]`. Negative / non-finite input maps to 0.
pub fn aces_filmic(x: f32) -> f32 {
    if !x.is_finite() || x <= 0.0 {
        return 0.0;
    }
    let v = (x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14);
    v.clamp(0.0, 1.0)
}

/// Apply exposure then ACES to an RGB triple.
pub fn tonemap_rgb(rgb: [f32; 3], exposure: f32) -> [f32; 3] {
    let e = if exposure.is_finite() && exposure > 0.0 {
        exposure
    } else {
        1.0
    };
    [
        aces_filmic(rgb[0] * e),
        aces_filmic(rgb[1] * e),
        aces_filmic(rgb[2] * e),
    ]
}

/// Rec. 709 luminance of a linear RGB triple.
pub fn luminance(rgb: [f32; 3]) -> f32 {
    0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]
}

/// Log2-luminance histogram over `[-10, +10]` EV, 64 bins.
/// Percentiles from a histogram are robust against a few very
/// bright pixels (sun disc, specular glints) that would wreck a
/// plain average — the classic auto-exposure failure mode.
#[derive(Debug, Clone, PartialEq)]
pub struct LuminanceHistogram {
    bins: [u32; 64],
    total: u64,
}

pub const HIST_MIN_EV: f32 = -10.0;
pub const HIST_MAX_EV: f32 = 10.0;

impl Default for LuminanceHistogram {
    fn default() -> Self {
        Self::new()
    }
}

impl LuminanceHistogram {
    pub fn new() -> Self {
        LuminanceHistogram {
            bins: [0; 64],
            total: 0,
        }
    }

    pub fn clear(&mut self) {
        self.bins = [0; 64];
        self.total = 0;
    }

    pub fn total(&self) -> u64 {
        self.total
    }

    /// Add one luminance sample. Non-positive / non-finite samples
    /// are ignored (black pixels carry no exposure information).
    pub fn add(&mut self, lum: f32) {
        if !lum.is_finite() || lum <= 0.0 {
            return;
        }
        let ev = lum.log2().clamp(HIST_MIN_EV, HIST_MAX_EV - f32::EPSILON);
        let idx = ((ev - HIST_MIN_EV) / (HIST_MAX_EV - HIST_MIN_EV) * 64.0) as usize;
        self.bins[idx.min(63)] += 1;
        self.total += 1;
    }

    pub fn add_rgb(&mut self, rgb: [f32; 3]) {
        self.add(luminance(rgb));
    }

    /// EV at percentile `p` in `[0, 1]`, or `None` when empty.
    pub fn percentile_ev(&self, p: f32) -> Option<f32> {
        if self.total == 0 {
            return None;
        }
        let target = (p.clamp(0.0, 1.0) * self.total as f32).ceil() as u64;
        let mut seen = 0u64;
        for (i, &count) in self.bins.iter().enumerate() {
            seen += count as u64;
            if seen >= target.max(1) {
                let bin_w = (HIST_MAX_EV - HIST_MIN_EV) / 64.0;
                return Some(HIST_MIN_EV + (i as f32 + 0.5) * bin_w);
            }
        }
        Some(HIST_MAX_EV)
    }

    /// Trimmed log-average EV between two percentiles — the meter
    /// reading. Trimming both tails ignores sky glare and crushed
    /// blacks, so the subject drives exposure.
    pub fn metered_ev(&self, low_p: f32, high_p: f32) -> Option<f32> {
        let lo = self.percentile_ev(low_p)?;
        let hi = self.percentile_ev(high_p)?;
        if hi <= lo {
            return Some(lo);
        }
        let bin_w = (HIST_MAX_EV - HIST_MIN_EV) / 64.0;
        let (mut sum, mut n) = (0.0f64, 0u64);
        for (i, &count) in self.bins.iter().enumerate() {
            let ev = HIST_MIN_EV + (i as f32 + 0.5) * bin_w;
            if ev >= lo && ev <= hi && count > 0 {
                sum += ev as f64 * count as f64;
                n += count as u64;
            }
        }
        if n == 0 {
            Some((lo + hi) * 0.5)
        } else {
            Some((sum / n as f64) as f32)
        }
    }
}

/// Auto-exposure tuning.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExposureConfig {
    /// Scene EV the meter aims for (middle-grey anchor).
    pub target_ev: f32,
    pub min_ev: f32,
    pub max_ev: f32,
    /// Artist compensation in stops, added after metering.
    pub compensation_stops: f32,
    /// Adaptation speed (1/s) when the scene gets brighter —
    /// eyes adapt down fast to avoid glare.
    pub adapt_down_per_sec: f32,
    /// Adaptation speed when the scene gets darker — slower, so
    /// entering shade does not pump brightness.
    pub adapt_up_per_sec: f32,
    /// If the 99th-percentile EV exceeds this, exposure is pulled
    /// down extra to protect highlights from clipping.
    pub highlight_guard_ev: f32,
}

impl Default for ExposureConfig {
    fn default() -> Self {
        ExposureConfig {
            target_ev: 0.0,
            min_ev: -4.0,
            max_ev: 4.0,
            compensation_stops: 0.0,
            adapt_down_per_sec: 2.5,
            adapt_up_per_sec: 0.8,
            highlight_guard_ev: 6.0,
        }
    }
}

impl ExposureConfig {
    pub fn sanitised(&self) -> ExposureConfig {
        let mut c = *self;
        if !c.target_ev.is_finite() {
            c.target_ev = 0.0;
        }
        if !c.min_ev.is_finite() {
            c.min_ev = -4.0;
        }
        if !c.max_ev.is_finite() {
            c.max_ev = 4.0;
        }
        if c.min_ev > c.max_ev {
            std::mem::swap(&mut c.min_ev, &mut c.max_ev);
        }
        if !c.compensation_stops.is_finite() {
            c.compensation_stops = 0.0;
        }
        c.adapt_down_per_sec = if c.adapt_down_per_sec.is_finite() {
            c.adapt_down_per_sec.clamp(0.01, 20.0)
        } else {
            2.5
        };
        c.adapt_up_per_sec = if c.adapt_up_per_sec.is_finite() {
            c.adapt_up_per_sec.clamp(0.01, 20.0)
        } else {
            0.8
        };
        if !c.highlight_guard_ev.is_finite() {
            c.highlight_guard_ev = 6.0;
        }
        c
    }
}

/// Stateful eye-adaptation. Feed one histogram per frame with the
/// frame delta; read [`AutoExposure::exposure_multiplier`].
#[derive(Debug, Clone)]
pub struct AutoExposure {
    config: ExposureConfig,
    current_ev: f32,
    primed: bool,
}

impl AutoExposure {
    pub fn new(config: ExposureConfig) -> Self {
        let config = config.sanitised();
        AutoExposure {
            current_ev: config.target_ev.clamp(config.min_ev, config.max_ev),
            config,
            primed: false,
        }
    }

    pub fn current_ev(&self) -> f32 {
        self.current_ev
    }

    /// Linear multiplier for the tonemap pass:
    /// `2^(compensation - current_ev)`.
    pub fn exposure_multiplier(&self) -> f32 {
        (self.config.compensation_stops - self.current_ev).exp2()
    }

    /// Desired EV for a histogram, before temporal adaptation.
    pub fn desired_ev(&self, hist: &LuminanceHistogram) -> Option<f32> {
        let metered = hist.metered_ev(0.1, 0.9)?;
        let mut desired = metered - self.config.target_ev;
        // Highlight guard: if the bright tail is far above the
        // meter reading, bias exposure down so it rolls off
        // through the filmic shoulder instead of clipping.
        if let Some(p99) = hist.percentile_ev(0.99) {
            let excess = p99 - self.config.highlight_guard_ev;
            if excess > 0.0 {
                desired += excess * 0.5;
            }
        }
        Some(desired.clamp(self.config.min_ev, self.config.max_ev))
    }

    /// Advance adaptation by `dt_seconds`. The first valid frame
    /// snaps (no fade-in from a wrong exposure on scene load);
    /// later frames move exponentially, faster toward brighter
    /// scenes than darker ones. Returns the multiplier.
    pub fn update(&mut self, hist: &LuminanceHistogram, dt_seconds: f32) -> f32 {
        if let Some(desired) = self.desired_ev(hist) {
            if !self.primed {
                self.current_ev = desired;
                self.primed = true;
            } else if dt_seconds.is_finite() && dt_seconds > 0.0 {
                let speed = if desired > self.current_ev {
                    self.config.adapt_down_per_sec
                } else {
                    self.config.adapt_up_per_sec
                };
                let k = 1.0 - (-speed * dt_seconds).exp();
                self.current_ev += (desired - self.current_ev) * k;
                self.current_ev = self
                    .current_ev
                    .clamp(self.config.min_ev, self.config.max_ev);
            }
        }
        self.exposure_multiplier()
    }
}
