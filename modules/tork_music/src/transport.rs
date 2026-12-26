//! Musical transport: tempo, beat/bar position, and quantisation
//! of transitions to the next beat or bar boundary.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quantize {
    Immediate,
    NextBeat,
    NextBar,
    /// Next multiple of `n` bars (e.g. 4-bar phrases).
    NextPhrase(u32),
}

#[derive(Clone, Copy, Debug)]
pub struct Transport {
    pub bpm: f32,
    pub beats_per_bar: u32,
    /// Position in beats since start (fractional).
    pub beat_pos: f64,
    pub playing: bool,
}

impl Transport {
    pub fn new(bpm: f32, beats_per_bar: u32) -> Self {
        Self { bpm: bpm.clamp(20.0, 300.0), beats_per_bar: beats_per_bar.max(1), beat_pos: 0.0, playing: true }
    }

    pub fn seconds_per_beat(&self) -> f64 {
        60.0 / self.bpm as f64
    }

    pub fn advance(&mut self, dt_seconds: f32) {
        if self.playing {
            self.beat_pos += dt_seconds as f64 / self.seconds_per_beat();
        }
    }

    pub fn beat_in_bar(&self) -> u32 {
        (self.beat_pos.floor() as i64).rem_euclid(self.beats_per_bar as i64) as u32
    }

    pub fn bar(&self) -> u64 {
        (self.beat_pos / self.beats_per_bar as f64).floor().max(0.0) as u64
    }

    /// Phase within the current beat, [0,1).
    pub fn beat_phase(&self) -> f32 {
        self.beat_pos.fract() as f32
    }

    /// Beat position at which a quantised transition fires.
    /// Exactly on a boundary counts as "now" only for Immediate;
    /// otherwise the *next* boundary is used so a request made on
    /// the downbeat does not fire with zero lookahead.
    pub fn quantize_target(&self, q: Quantize) -> f64 {
        let unit = match q {
            Quantize::Immediate => return self.beat_pos,
            Quantize::NextBeat => 1.0,
            Quantize::NextBar => self.beats_per_bar as f64,
            Quantize::NextPhrase(n) => self.beats_per_bar as f64 * n.max(1) as f64,
        };
        ((self.beat_pos / unit).floor() + 1.0) * unit
    }

    /// Seconds until the quantised boundary.
    pub fn seconds_until(&self, q: Quantize) -> f64 {
        (self.quantize_target(q) - self.beat_pos) * self.seconds_per_beat()
    }
}
