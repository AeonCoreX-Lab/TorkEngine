//! DSP graph model with CPU reference processing: gain, biquad EQ
//! (RBJ cookbook coefficients), and a feed-forward compressor.
//! Nodes form a linear chain; `process` runs samples through it.
//! This is the reference the audio backend mirrors — not a
//! real-time audio callback.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BiquadKind {
    LowPass,
    HighPass,
    Peaking,
    LowShelf,
    HighShelf,
}

#[derive(Clone, Copy, Debug)]
pub struct Biquad {
    pub kind: BiquadKind,
    pub freq_hz: f32,
    pub q: f32,
    pub gain_db: f32,
    // Coefficients + state.
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl Biquad {
    pub fn new(kind: BiquadKind, freq_hz: f32, q: f32, gain_db: f32, sample_rate: f32) -> Self {
        let mut bq = Self {
            kind,
            freq_hz,
            q,
            gain_db,
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        };
        bq.recompute(sample_rate);
        bq
    }

    /// RBJ Audio EQ Cookbook coefficients.
    pub fn recompute(&mut self, sample_rate: f32) {
        let sr = sample_rate.max(1000.0);
        let f = self.freq_hz.clamp(10.0, sr * 0.49);
        let w = 2.0 * std::f32::consts::PI * f / sr;
        let (sin_w, cos_w) = (w.sin(), w.cos());
        let alpha = sin_w / (2.0 * self.q.max(0.1));
        let a = 10f32.powf(self.gain_db / 40.0);
        let (b0, b1, b2, a0, a1, a2) = match self.kind {
            BiquadKind::LowPass => (
                (1.0 - cos_w) / 2.0,
                1.0 - cos_w,
                (1.0 - cos_w) / 2.0,
                1.0 + alpha,
                -2.0 * cos_w,
                1.0 - alpha,
            ),
            BiquadKind::HighPass => (
                (1.0 + cos_w) / 2.0,
                -(1.0 + cos_w),
                (1.0 + cos_w) / 2.0,
                1.0 + alpha,
                -2.0 * cos_w,
                1.0 - alpha,
            ),
            BiquadKind::Peaking => (
                1.0 + alpha * a,
                -2.0 * cos_w,
                1.0 - alpha * a,
                1.0 + alpha / a,
                -2.0 * cos_w,
                1.0 - alpha / a,
            ),
            BiquadKind::LowShelf => {
                let t = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) - (a - 1.0) * cos_w + t),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * cos_w),
                    a * ((a + 1.0) - (a - 1.0) * cos_w - t),
                    (a + 1.0) + (a - 1.0) * cos_w + t,
                    -2.0 * ((a - 1.0) + (a + 1.0) * cos_w),
                    (a + 1.0) + (a - 1.0) * cos_w - t,
                )
            }
            BiquadKind::HighShelf => {
                let t = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) + (a - 1.0) * cos_w + t),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * cos_w),
                    a * ((a + 1.0) + (a - 1.0) * cos_w - t),
                    (a + 1.0) - (a - 1.0) * cos_w + t,
                    2.0 * ((a - 1.0) - (a + 1.0) * cos_w),
                    (a + 1.0) - (a - 1.0) * cos_w - t,
                )
            }
        };
        self.b0 = b0 / a0;
        self.b1 = b1 / a0;
        self.b2 = b2 / a0;
        self.a1 = a1 / a0;
        self.a2 = a2 / a0;
    }

    pub fn process_sample(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2
            - self.a1 * self.y1
            - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }

    pub fn reset(&mut self) {
        self.x1 = 0.0;
        self.x2 = 0.0;
        self.y1 = 0.0;
        self.y2 = 0.0;
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Compressor {
    pub threshold_db: f32,
    pub ratio: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    pub makeup_db: f32,
    envelope: f32,
    gain_reduction_db: f32,
}

impl Compressor {
    pub fn new(threshold_db: f32, ratio: f32, attack_ms: f32, release_ms: f32) -> Self {
        Self {
            threshold_db,
            ratio: ratio.max(1.0),
            attack_ms,
            release_ms,
            makeup_db: 0.0,
            envelope: 0.0,
            gain_reduction_db: 0.0,
        }
    }

    pub fn gain_reduction_db(&self) -> f32 {
        self.gain_reduction_db
    }

    pub fn process_sample(&mut self, x: f32, sample_rate: f32) -> f32 {
        let level = x.abs();
        let attack = (-1.0 / (self.attack_ms.max(0.01) * 0.001 * sample_rate)).exp();
        let release = (-1.0 / (self.release_ms.max(0.01) * 0.001 * sample_rate)).exp();
        let coeff = if level > self.envelope { attack } else { release };
        self.envelope = coeff * self.envelope + (1.0 - coeff) * level;
        let env_db = 20.0 * self.envelope.max(1e-9).log10();
        let over = env_db - self.threshold_db;
        self.gain_reduction_db = if over > 0.0 {
            over * (1.0 - 1.0 / self.ratio)
        } else {
            0.0
        };
        let gain = 10f32.powf((-self.gain_reduction_db + self.makeup_db) / 20.0);
        x * gain
    }
}

#[derive(Clone, Debug)]
pub enum DspNode {
    Gain(f32),
    Biquad(Biquad),
    Compressor(Compressor),
}

/// Linear DSP chain (the graph is a chain for now; branching/sends
/// are queued — see README).
#[derive(Clone, Debug)]
pub struct DspChain {
    pub nodes: Vec<DspNode>,
    pub sample_rate: f32,
}

impl DspChain {
    pub fn new(sample_rate: f32) -> Self {
        Self { nodes: Vec::new(), sample_rate }
    }
    pub fn push(&mut self, node: DspNode) {
        self.nodes.push(node);
    }
    pub fn process(&mut self, samples: &mut [f32]) {
        for sample in samples.iter_mut() {
            let mut v = *sample;
            for node in &mut self.nodes {
                v = match node {
                    DspNode::Gain(g) => v * *g,
                    DspNode::Biquad(bq) => bq.process_sample(v),
                    DspNode::Compressor(c) => c.process_sample(v, self.sample_rate),
                };
            }
            *sample = v;
        }
    }
}

pub fn db_to_gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}
pub fn gain_to_db(gain: f32) -> f32 {
    20.0 * gain.max(1e-9).log10()
}
pub fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}
