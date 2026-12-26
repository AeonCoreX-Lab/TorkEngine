//! Batched APIs: one call spatializes / mixes every source.
//! There is deliberately no per-entity entry point — the same
//! shape the Steam Audio backend uses, so swapping backends does
//! not change call sites (one crossing per batch, not per source).

use crate::math::clamp;
use crate::model::{spatialize, Listener, Source, SpatialGain};

/// Spatialize `sources` for `listener` into `out`.
/// Returns how many entries were written (min of the two lengths).
pub fn spatialize_batch(sources: &[Source], listener: &Listener, out: &mut [SpatialGain]) -> usize {
    let n = sources.len().min(out.len());
    for i in 0..n {
        out[i] = spatialize(&sources[i], listener);
    }
    n
}

/// One source's mono input block for the mixer.
#[derive(Clone, Copy)]
pub struct SourceInput<'a> {
    pub source: Source,
    /// Mono samples for this block (any length; read with doppler
    /// resampling, held at the last sample past the end).
    pub mono: &'a [f32],
}

/// Per-slot DSP state kept across blocks (filter, delay line,
/// resample phase). Slots are positional: keep source order stable
/// across blocks, or call [`Mixer::reset_slot`] when a slot is
/// reused for a different sound.
#[derive(Clone, Debug)]
struct SlotState {
    lowpass: f32,
    delay: Vec<f32>,
    delay_pos: usize,
    phase: f64,
    prev_gain_l: f32,
    prev_gain_r: f32,
    primed: bool,
}

impl SlotState {
    fn new(max_delay_samples: usize) -> Self {
        SlotState {
            lowpass: 0.0,
            delay: vec![0.0; max_delay_samples.max(1)],
            delay_pos: 0,
            phase: 0.0,
            prev_gain_l: 0.0,
            prev_gain_r: 0.0,
            primed: false,
        }
    }
}

/// Stereo mixer over the pure-Rust model: per source it applies
/// doppler resampling (linear interpolation), an occlusion/air
/// one-pole low-pass, fractional ITD delay on the far ear, and
/// click-free gain ramps across the block, then sums to
/// interleaved stereo. Output is *added* into `out` so several
/// mixers/buses can accumulate; zero it first for a fresh block.
pub struct Mixer {
    sample_rate: f32,
    slots: Vec<SlotState>,
    gains: Vec<SpatialGain>,
}

impl Mixer {
    pub fn new(sample_rate: f32) -> Self {
        Mixer {
            sample_rate: if sample_rate > 0.0 { sample_rate } else { 48_000.0 },
            slots: Vec::new(),
            gains: Vec::new(),
        }
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    /// Pre-size per-slot state so `mix` does not allocate.
    pub fn ensure_capacity(&mut self, sources: usize) {
        let max_delay = (0.001 * self.sample_rate) as usize + 2; // 1 ms > max ITD
        while self.slots.len() < sources {
            self.slots.push(SlotState::new(max_delay));
        }
        if self.gains.len() < sources {
            self.gains.resize(sources, SpatialGain::default());
        }
    }

    pub fn reset_slot(&mut self, slot: usize) {
        if let Some(s) = self.slots.get_mut(slot) {
            s.lowpass = 0.0;
            s.delay.iter_mut().for_each(|v| *v = 0.0);
            s.phase = 0.0;
            s.primed = false;
        }
    }

    /// Gains computed by the most recent `mix` call (for meters /
    /// culling / feeding a binaural backend instead).
    pub fn last_gains(&self) -> &[SpatialGain] {
        &self.gains
    }

    /// Mix one block. `out` is interleaved stereo (L,R,L,R,…);
    /// its frame count is `out.len() / 2`.
    pub fn mix(&mut self, inputs: &[SourceInput], listener: &Listener, out: &mut [f32]) {
        let frames = out.len() / 2;
        if frames == 0 || inputs.is_empty() {
            return;
        }
        self.ensure_capacity(inputs.len());
        // One batch spatialization for the whole block (no alloc).
        for (i, input) in inputs.iter().enumerate() {
            self.gains[i] = spatialize(&input.source, listener);
        }

        for (idx, input) in inputs.iter().enumerate() {
            let g = self.gains[idx];
            if input.mono.is_empty() || (g.left == 0.0 && g.right == 0.0) {
                // Still advance phase so timing stays consistent.
                self.slots[idx].phase += frames as f64 * g.doppler as f64;
                continue;
            }
            let slot = &mut self.slots[idx];
            if !slot.primed {
                slot.prev_gain_l = g.left;
                slot.prev_gain_r = g.right;
                slot.primed = true;
            }
            // Low-pass coefficient from occlusion muffle + air HF.
            let openness = clamp(g.muffle * (0.35 + 0.65 * g.air_bands[2]), 0.02, 1.0);
            let alpha = 1.0 - (-2.0 * std::f32::consts::PI * (400.0 + 11_600.0 * openness)
                / self.sample_rate)
                .exp();
            let delay_samples = g.itd_seconds * self.sample_rate;
            let ring = slot.delay.len();
            let last = input.mono.len() - 1;

            for frame in 0..frames {
                // Doppler resampling with linear interpolation.
                let pos = slot.phase;
                let i0 = pos.floor();
                let frac = (pos - i0) as f32;
                let a = input.mono[(i0 as usize).min(last)];
                let b = input.mono[((i0 as usize) + 1).min(last)];
                let sample = a + (b - a) * frac;
                slot.phase += g.doppler as f64;

                slot.lowpass += alpha * (sample - slot.lowpass);
                let filtered = slot.lowpass;

                // Fractional delay line for the far ear.
                slot.delay[slot.delay_pos] = filtered;
                let read = slot.delay_pos as f32 - delay_samples;
                let read_wrapped = read.rem_euclid(ring as f32);
                let r0 = read_wrapped.floor() as usize % ring;
                let r1 = (r0 + 1) % ring;
                let rfrac = read_wrapped - read_wrapped.floor();
                let delayed = slot.delay[r0] + (slot.delay[r1] - slot.delay[r0]) * rfrac;
                slot.delay_pos = (slot.delay_pos + 1) % ring;

                // Gain ramp across the block (anti-zipper).
                let t = (frame + 1) as f32 / frames as f32;
                let gl = slot.prev_gain_l + (g.left - slot.prev_gain_l) * t;
                let gr = slot.prev_gain_r + (g.right - slot.prev_gain_r) * t;
                let (l, r) = if g.delay_left {
                    (delayed * gl, filtered * gr)
                } else {
                    (filtered * gl, delayed * gr)
                };
                out[frame * 2] += l;
                out[frame * 2 + 1] += r;
            }
            slot.prev_gain_l = g.left;
            slot.prev_gain_r = g.right;
            // Keep phase bounded; blocks are contiguous streams, so
            // carry only the fractional overshoot into the next
            // block's fresh input slice.
            slot.phase -= input.mono.len() as f64;
            if slot.phase < 0.0 {
                slot.phase = 0.0;
            }
        }
    }
}
