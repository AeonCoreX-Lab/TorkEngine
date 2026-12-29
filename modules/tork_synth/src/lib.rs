//! tork_synth — procedural audio synthesis for TorkEngine.
//!
//! Own Rust implementation inspired by SoLoud (zlib/libpng) and
//! Pure Data / libpd (BSD-3-Clause) concepts: small node graph of
//! oscillators -> ADSR envelope -> biquad filter -> feedback delay,
//! rendered in blocks. No upstream code copied; the FFI paths for
//! libpd/SoLoud stay queued behind compile-time features in the
//! registry. This crate is the always-available runtime-tier synth
//! for UI sounds, procedural ambience and prototyping.
//!
//! [`faust_ambient`] is build-time Faust DSP: own `.dsp`
//! sources (leaves/water ambience) compiled by the Faust
//! compiler to checked-in Rust, so the runtime is just the
//! generated sample loop. The `faust-codegen` feature
//! (never default) regenerates at build time.

pub mod faust_ambient;
pub mod pd_ffi;
pub mod soloud_ffi;

use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Waveform {
    Sine,
    Square,
    Saw,
    Triangle,
    Noise,
}

#[derive(Clone, Copy, Debug)]
pub struct Adsr {
    pub attack_s: f32,
    pub decay_s: f32,
    pub sustain: f32,
    pub release_s: f32,
}

impl Default for Adsr {
    fn default() -> Self {
        Self { attack_s: 0.01, decay_s: 0.1, sustain: 0.7, release_s: 0.2 }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Stage {
    Attack,
    Decay,
    Sustain,
    Release,
    Done,
}

/// One synth voice: oscillator + envelope.
pub struct Voice {
    pub waveform: Waveform,
    pub freq_hz: f32,
    pub gain: f32,
    pub adsr: Adsr,
    phase: f32,
    stage: Stage,
    level: f32,
    noise_state: u32,
}

impl Voice {
    pub fn new(waveform: Waveform, freq_hz: f32, gain: f32, adsr: Adsr, seed: u32) -> Self {
        Self {
            waveform,
            freq_hz,
            gain,
            adsr,
            phase: 0.0,
            stage: Stage::Attack,
            level: 0.0,
            noise_state: seed | 1,
        }
    }

    pub fn note_off(&mut self) {
        if self.stage != Stage::Done {
            self.stage = Stage::Release;
        }
    }

    pub fn is_done(&self) -> bool {
        self.stage == Stage::Done
    }

    fn osc(&mut self, sample_rate: f32) -> f32 {
        let p = self.phase;
        let v = match self.waveform {
            Waveform::Sine => (p * TAU).sin(),
            Waveform::Square => if p < 0.5 { 1.0 } else { -1.0 },
            Waveform::Saw => 2.0 * p - 1.0,
            Waveform::Triangle => 1.0 - 4.0 * (p - 0.5).abs(),
            Waveform::Noise => {
                // xorshift32, deterministic per voice seed.
                let mut x = self.noise_state;
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                self.noise_state = x;
                (x as f32 / u32::MAX as f32) * 2.0 - 1.0
            }
        };
        self.phase = (self.phase + self.freq_hz / sample_rate).fract();
        v
    }

    fn envelope(&mut self, sample_rate: f32) -> f32 {
        let a = self.adsr;
        match self.stage {
            Stage::Attack => {
                self.level += 1.0 / (a.attack_s.max(1e-4) * sample_rate);
                if self.level >= 1.0 {
                    self.level = 1.0;
                    self.stage = Stage::Decay;
                }
            }
            Stage::Decay => {
                let step = (1.0 - a.sustain) / (a.decay_s.max(1e-4) * sample_rate);
                self.level -= step;
                if self.level <= a.sustain {
                    self.level = a.sustain;
                    self.stage = Stage::Sustain;
                }
            }
            Stage::Sustain => self.level = a.sustain,
            Stage::Release => {
                self.level -= a.sustain.max(0.01) / (a.release_s.max(1e-4) * sample_rate);
                if self.level <= 0.0 {
                    self.level = 0.0;
                    self.stage = Stage::Done;
                }
            }
            Stage::Done => self.level = 0.0,
        }
        self.level
    }

    /// Render-add this voice into `out` (mono).
    pub fn render(&mut self, out: &mut [f32], sample_rate: f32) {
        for s in out.iter_mut() {
            if self.stage == Stage::Done {
                break;
            }
            *s += self.osc(sample_rate) * self.envelope(sample_rate) * self.gain;
        }
    }
}

/// RBJ biquad lowpass.
pub struct BiquadLowpass {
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

impl BiquadLowpass {
    pub fn new(cutoff_hz: f32, q: f32, sample_rate: f32) -> Self {
        let w = TAU * cutoff_hz / sample_rate;
        let alpha = w.sin() / (2.0 * q.max(0.1));
        let cos = w.cos();
        let a0 = 1.0 + alpha;
        Self {
            b0: ((1.0 - cos) / 2.0) / a0,
            b1: (1.0 - cos) / a0,
            b2: ((1.0 - cos) / 2.0) / a0,
            a1: (-2.0 * cos) / a0,
            a2: (1.0 - alpha) / a0,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        }
    }

    pub fn process(&mut self, buf: &mut [f32]) {
        for s in buf.iter_mut() {
            let x = *s;
            let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2
                - self.a1 * self.y1
                - self.a2 * self.y2;
            self.x2 = self.x1;
            self.x1 = x;
            self.y2 = self.y1;
            self.y1 = y;
            *s = y;
        }
    }
}

/// Feedback delay line.
pub struct Delay {
    buf: Vec<f32>,
    pos: usize,
    pub feedback: f32,
    pub wet: f32,
}

impl Delay {
    pub fn new(delay_s: f32, feedback: f32, wet: f32, sample_rate: f32) -> Self {
        let n = ((delay_s * sample_rate) as usize).max(1);
        Self { buf: vec![0.0; n], pos: 0, feedback: feedback.clamp(0.0, 0.95), wet }
    }

    pub fn process(&mut self, buf: &mut [f32]) {
        for s in buf.iter_mut() {
            let delayed = self.buf[self.pos];
            self.buf[self.pos] = *s + delayed * self.feedback;
            *s += delayed * self.wet;
            self.pos = (self.pos + 1) % self.buf.len();
        }
    }
}

/// Voice pool + master filter/delay chain. Block rendering, no
/// per-sample allocation.
pub struct Synth {
    pub sample_rate: f32,
    voices: Vec<Voice>,
    filter: Option<BiquadLowpass>,
    delay: Option<Delay>,
    seed_counter: u32,
}

impl Synth {
    pub fn new(sample_rate: f32) -> Self {
        Self { sample_rate, voices: Vec::new(), filter: None, delay: None, seed_counter: 1 }
    }

    pub fn set_filter(&mut self, cutoff_hz: f32, q: f32) {
        self.filter = Some(BiquadLowpass::new(cutoff_hz, q, self.sample_rate));
    }

    pub fn set_delay(&mut self, delay_s: f32, feedback: f32, wet: f32) {
        self.delay = Some(Delay::new(delay_s, feedback, wet, self.sample_rate));
    }

    pub fn note_on(&mut self, waveform: Waveform, freq_hz: f32, gain: f32, adsr: Adsr) -> usize {
        self.seed_counter = self.seed_counter.wrapping_mul(2654435761);
        self.voices.push(Voice::new(waveform, freq_hz, gain, adsr, self.seed_counter));
        self.voices.len() - 1
    }

    pub fn note_off(&mut self, voice: usize) {
        if let Some(v) = self.voices.get_mut(voice) {
            v.note_off();
        }
    }

    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| !v.is_done()).count()
    }

    /// Render a mono block into `out` (zeroed first).
    pub fn render(&mut self, out: &mut [f32]) {
        for s in out.iter_mut() {
            *s = 0.0;
        }
        for v in self.voices.iter_mut() {
            v.render(out, self.sample_rate);
        }
        if let Some(f) = self.filter.as_mut() {
            f.process(out);
        }
        if let Some(d) = self.delay.as_mut() {
            d.process(out);
        }
        // Soft clip to [-1, 1].
        for s in out.iter_mut() {
            *s = s.tanh();
        }
        self.voices.retain(|v| !v.is_done());
    }
}

/// MIDI note number to frequency (A4 = 69 = 440 Hz).
pub fn midi_to_hz(note: u8) -> f32 {
    440.0 * 2f32.powf((note as f32 - 69.0) / 12.0)
}
