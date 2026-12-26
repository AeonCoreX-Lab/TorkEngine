//! Temporal jitter: the Halton(2, 3) sub-pixel camera offset
//! sequence FSR expects, one offset per frame.
//!
//! FSR's temporal accumulation reconstructs detail above the render
//! resolution only if successive frames sample the scene at known
//! sub-pixel offsets. AMD's guidance: a Halton sequence whose phase
//! count grows with the upscale ratio, `8 * ratio^2` phases, offsets
//! in render pixels centred on zero (`[-0.5, 0.5)`).

/// Radical inverse of `index` in `base` — the Halton building block.
/// `index` starts at 1; index 0 maps to 0.0.
pub fn radical_inverse(mut index: u32, base: u32) -> f32 {
    let mut result = 0.0f32;
    let mut fraction = 1.0f32 / base as f32;
    while index > 0 {
        result += fraction * (index % base) as f32;
        index /= base;
        fraction /= base as f32;
    }
    result
}

/// Number of jitter phases for an upscale ratio, per AMD's
/// `8 * ratio^2` guidance, clamped to `[1, 64]` so a pathological
/// ratio cannot produce an effectively non-repeating sequence.
pub fn phase_count(upscale_ratio: f32) -> u32 {
    if !upscale_ratio.is_finite() || upscale_ratio <= 0.0 {
        return 1;
    }
    ((8.0 * upscale_ratio * upscale_ratio).round() as u32).clamp(1, 64)
}

/// A repeating Halton(2, 3) jitter sequence for one upscale ratio.
/// Recreate (or `reset`) it whenever the render size changes, and
/// tell the upscaler to reset its history at the same moment.
#[derive(Debug, Clone)]
pub struct JitterSequence {
    phases: u32,
    frame: u64,
}

impl JitterSequence {
    pub fn new(upscale_ratio: f32) -> Self {
        JitterSequence {
            phases: phase_count(upscale_ratio),
            frame: 0,
        }
    }

    pub fn phases(&self) -> u32 {
        self.phases
    }

    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// Offset for an absolute frame index, in render pixels, each
    /// component in `[-0.5, 0.5)`. Pure: does not advance state.
    pub fn offset_at(&self, frame: u64) -> (f32, f32) {
        // Halton indices start at 1; frame 0 uses index 1 so the
        // first frame is already off-centre.
        let index = (frame % self.phases as u64) as u32 + 1;
        (
            radical_inverse(index, 2) - 0.5,
            radical_inverse(index, 3) - 0.5,
        )
    }

    /// Offset for the current frame, then advance. This is the
    /// per-frame call in the render loop.
    pub fn next_offset(&mut self) -> (f32, f32) {
        let offset = self.offset_at(self.frame);
        self.frame += 1;
        offset
    }

    /// Restart the sequence (resize, quality-mode change, camera
    /// cut). Pair with an upscaler history reset.
    pub fn reset(&mut self) {
        self.frame = 0;
    }
}
