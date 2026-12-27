//! Stateful temporal accumulator: display-resolution history
//! (colour + sample weight + linear depth, ping-ponged) and the
//! per-frame process loop. This is the CPU reference for
//! `shaders/temporal_upscale.glsl`; the GPU version keeps the
//! same three history surfaces as textures and swaps bindings
//! instead of buffers.

use super::kernel::{
    bilinear_sample, clamp_history, corrected_motion_vector, depth_confidence,
    dilated_sample, lanczos2, linearize_depth, nearest_texel, neighbourhood_box,
    upsample_lanczos_weighted,
};
use super::{
    check_descriptor, FrameInput, FrameStats, Rgb, TemporalConfig, TemporalError,
    TemporalPushConstants,
};
use crate::descriptor::CompositorPassDescriptor;
use crate::params::Exposure;

pub struct TemporalAccumulator {
    config: TemporalConfig,
    /// Exposure-normalised accumulated colour, output size.
    history_color: Vec<Rgb>,
    /// Accumulated sample count per pixel, capped at
    /// `max_history_samples`.
    history_weight: Vec<f32>,
    /// Linear view depth of the accumulated surface per pixel.
    history_depth: Vec<f32>,
    /// Presentation output of the last frame: history colour
    /// multiplied back by that frame's exposure.
    output: Vec<Rgb>,
    scratch_color: Vec<Rgb>,
    scratch_weight: Vec<f32>,
    scratch_depth: Vec<f32>,
    // Per-input-texel precomputation (dilation + clamp box),
    // reused across frames. Values identical to evaluating
    // kernel::dilated_sample / neighbourhood_box per output
    // pixel; output pixels sharing a centre texel share these.
    pre_depth: Vec<f32>,
    pre_motion: Vec<(f32, f32)>,
    pre_reactivity: Vec<f32>,
    pre_box_lo: Vec<Rgb>,
    pre_box_hi: Vec<Rgb>,
    history_valid: bool,
    prev_jitter: (f32, f32),
    frames_processed: u64,
}

impl TemporalAccumulator {
    pub fn new(config: TemporalConfig) -> Result<Self, TemporalError> {
        config.validate()?;
        let n = config.output_pixels();
        let m = config.input_pixels();
        Ok(TemporalAccumulator {
            config,
            history_color: vec![[0.0; 3]; n],
            history_weight: vec![0.0; n],
            history_depth: vec![0.0; n],
            output: vec![[0.0; 3]; n],
            scratch_color: vec![[0.0; 3]; n],
            scratch_weight: vec![0.0; n],
            scratch_depth: vec![0.0; n],
            pre_depth: vec![0.0; m],
            pre_motion: vec![(0.0, 0.0); m],
            pre_reactivity: vec![0.0; m],
            pre_box_lo: vec![[0.0; 3]; m],
            pre_box_hi: vec![[0.0; 3]; m],
            history_valid: false,
            prev_jitter: (0.0, 0.0),
            frames_processed: 0,
        })
    }

    pub fn from_descriptor(
        descriptor: &CompositorPassDescriptor,
    ) -> Result<Self, TemporalError> {
        Self::new(TemporalConfig::from_descriptor(descriptor)?)
    }

    pub fn config(&self) -> &TemporalConfig {
        &self.config
    }

    pub fn config_mut(&mut self) -> &mut TemporalConfig {
        &mut self.config
    }

    /// Change sizes (resize, quality-mode or DRS step that the
    /// caller decides is a history break). Always resets
    /// history: reprojecting across a size change without
    /// resampling the history surfaces would smear.
    pub fn resize(
        &mut self,
        input_size: (u32, u32),
        output_size: (u32, u32),
    ) -> Result<(), TemporalError> {
        let mut config = self.config;
        config.input_size = input_size;
        config.output_size = output_size;
        config.validate()?;
        self.config = config;
        let n = config.output_pixels();
        self.history_color = vec![[0.0; 3]; n];
        self.history_weight = vec![0.0; n];
        self.history_depth = vec![0.0; n];
        self.output = vec![[0.0; 3]; n];
        self.scratch_color = vec![[0.0; 3]; n];
        self.scratch_weight = vec![0.0; n];
        self.scratch_depth = vec![0.0; n];
        let m = config.input_pixels();
        self.pre_depth = vec![0.0; m];
        self.pre_motion = vec![(0.0, 0.0); m];
        self.pre_reactivity = vec![0.0; m];
        self.pre_box_lo = vec![[0.0; 3]; m];
        self.pre_box_hi = vec![[0.0; 3]; m];
        self.reset();
        Ok(())
    }

    /// Drop history (camera cut). Next frame is current-only.
    pub fn reset(&mut self) {
        self.history_valid = false;
        self.prev_jitter = (0.0, 0.0);
    }

    pub fn history_valid(&self) -> bool {
        self.history_valid
    }

    pub fn frames_processed(&self) -> u64 {
        self.frames_processed
    }

    /// Last frame's presentation output, output size, linear HDR
    /// with exposure applied, pre-tonemapping, pre-sharpening.
    pub fn output(&self) -> &[Rgb] {
        &self.output
    }

    /// Exposure-normalised history colour (what the next frame
    /// reprojects, and what the shader's history texture holds).
    pub fn history_color(&self) -> &[Rgb] {
        &self.history_color
    }

    pub fn history_weight(&self) -> &[f32] {
        &self.history_weight
    }

    pub fn history_depth(&self) -> &[f32] {
        &self.history_depth
    }

    /// Push constants for dispatching the shader for the frame
    /// described by `descriptor`, given current history state.
    pub fn push_constants(
        &self,
        descriptor: &CompositorPassDescriptor,
    ) -> TemporalPushConstants {
        TemporalPushConstants::from_frame(
            &self.config,
            descriptor,
            self.prev_jitter,
            self.history_valid,
        )
    }

    fn validate_frame(
        &self,
        descriptor: &CompositorPassDescriptor,
        frame: &FrameInput,
    ) -> Result<(), TemporalError> {
        self.config.validate()?;
        check_descriptor(
            descriptor,
            self.config.input_size,
            self.config.output_size,
        )?;
        let n = self.config.input_pixels();
        if frame.color.len() != n {
            return Err(TemporalError::ColorLengthMismatch);
        }
        if frame.depth.len() != n {
            return Err(TemporalError::DepthLengthMismatch);
        }
        if frame.motion_vectors.len() != n {
            return Err(TemporalError::MotionVectorLengthMismatch);
        }
        if let Some(mask) = frame.reactive_mask {
            if mask.len() != n {
                return Err(TemporalError::ReactiveMaskLengthMismatch);
            }
        }
        if let Some(mask) = frame.transparency_mask {
            if mask.len() != n {
                return Err(TemporalError::TransparencyMaskLengthMismatch);
            }
        }
        // Total input validation, same philosophy as the rest of
        // the crate: a bad buffer is an error here instead of a
        // silently wrong image. The GPU contract requires the
        // same guarantees from the renderer.
        for c in frame.color {
            if !(c[0].is_finite() && c[1].is_finite() && c[2].is_finite()) {
                return Err(TemporalError::NonFiniteColor);
            }
        }
        for d in frame.depth {
            if !(d.is_finite() && (0.0..=1.0).contains(d)) {
                return Err(TemporalError::DepthOutOfRange);
            }
        }
        for mv in frame.motion_vectors {
            if !(mv.0.is_finite() && mv.1.is_finite()) {
                return Err(TemporalError::NonFiniteMotionVector);
            }
        }
        for mask in [frame.reactive_mask, frame.transparency_mask]
            .into_iter()
            .flatten()
        {
            for v in mask {
                if !(v.is_finite() && (0.0..=1.0).contains(v)) {
                    return Err(TemporalError::MaskOutOfRange);
                }
            }
        }
        Ok(())
    }

    /// Accumulate one frame. On error, history and output are
    /// left exactly as they were.
    pub fn process(
        &mut self,
        descriptor: &CompositorPassDescriptor,
        frame: &FrameInput,
    ) -> Result<FrameStats, TemporalError> {
        self.validate_frame(descriptor, frame)?;
        let config = self.config;
        let params = descriptor.params;
        let exposure = match params.exposure {
            Exposure::Auto => 1.0,
            Exposure::Manual(v) => v,
        };
        let jitter = descriptor.jitter_offset;
        let (in_w, in_h) = (config.input_size.0 as f32, config.input_size.1 as f32);
        let (out_w, out_h) = (config.output_size.0, config.output_size.1);
        let scale_x = in_w / out_w as f32;
        let scale_y = in_h / out_h as f32;

        // Defensive: config_mut may have changed sizes without
        // resize(); never index stale buffers.
        if self.history_color.len() != config.output_pixels()
            || self.pre_depth.len() != config.input_pixels()
        {
            let n = config.output_pixels();
            let m = config.input_pixels();
            self.history_color = vec![[0.0; 3]; n];
            self.history_weight = vec![0.0; n];
            self.history_depth = vec![0.0; n];
            self.output = vec![[0.0; 3]; n];
            self.scratch_color = vec![[0.0; 3]; n];
            self.scratch_weight = vec![0.0; n];
            self.scratch_depth = vec![0.0; n];
            self.pre_depth = vec![0.0; m];
            self.pre_motion = vec![(0.0, 0.0); m];
            self.pre_reactivity = vec![0.0; m];
            self.pre_box_lo = vec![[0.0; 3]; m];
            self.pre_box_hi = vec![[0.0; 3]; m];
            self.history_valid = false;
        }
        let use_history = self.history_valid && !params.reset_history;

        // Per-input-texel dilation + clamp box, computed once;
        // output pixels sharing a centre texel share the result.
        for ty in 0..config.input_size.1 as i32 {
            for tx in 0..config.input_size.0 as i32 {
                let idx = (ty as u32 * config.input_size.0 + tx as u32) as usize;
                let dilated = dilated_sample(
                    frame.depth,
                    frame.motion_vectors,
                    frame.reactive_mask,
                    frame.transparency_mask,
                    config.input_size,
                    (tx, ty),
                    params.depth.inverted,
                );
                self.pre_depth[idx] = linearize_depth(dilated.depth, &params.depth);
                let mv = corrected_motion_vector(
                    (
                        dilated.motion_vector.0 * params.motion_vector_scale.0,
                        dilated.motion_vector.1 * params.motion_vector_scale.1,
                    ),
                    jitter,
                    self.prev_jitter,
                    config.motion_vectors_include_jitter,
                );
                // Render pixels -> output pixels, once per texel.
                self.pre_motion[idx] = (mv.0 / scale_x, mv.1 / scale_y);
                self.pre_reactivity[idx] = (dilated.reactive
                    * params.reactive_mask_scale
                    + dilated.transparency
                        * params.transparency_composition_scale)
                    .clamp(0.0, 1.0);
                if use_history {
                    let (lo, hi) = neighbourhood_box(
                        frame.color,
                        config.input_size,
                        (tx, ty),
                        exposure,
                        config.clamp_gamma,
                    );
                    self.pre_box_lo[idx] = lo;
                    self.pre_box_hi[idx] = hi;
                }
            }
        }

        // Separable axis data: Lanczos weights, tap base and
        // sample weight per output column/row.
        let axis = |out_len: u32, scale: f32, jitter: f32| {
            let mut bases = Vec::with_capacity(out_len as usize);
            let mut weights = Vec::with_capacity(out_len as usize);
            let mut sample_weights = Vec::with_capacity(out_len as usize);
            let mut centres = Vec::with_capacity(out_len as usize);
            for i in 0..out_len {
                let rp = (i as f32 + 0.5) * scale - 0.5;
                let sp = rp + jitter;
                let base = sp.floor() as i32 - 1;
                let mut w = [0.0f32; 4];
                for k in 0..4 {
                    w[k] = lanczos2(sp - (base + k as i32) as f32);
                }
                bases.push(base);
                weights.push(w);
                sample_weights.push(lanczos2(sp - sp.round()));
                centres.push(rp.round() as i32);
            }
            (bases, weights, sample_weights, centres)
        };
        let (base_x, wx, kwx, centre_x) = axis(out_w, scale_x, jitter.0);
        let (base_y, wy, kwy, centre_y) = axis(out_h, scale_y, jitter.1);

        let mut weight_sum = 0.0f64;
        let mut disoccluded = 0usize;
        let mut reactive_count = 0usize;
        let mut history_used = 0usize;

        for y in 0..out_h {
            let cy = centre_y[y as usize]
                .clamp(0, config.input_size.1 as i32 - 1) as u32;
            for x in 0..out_w {
                let idx = (y * out_w + x) as usize;
                let current = upsample_lanczos_weighted(
                    frame.color,
                    config.input_size,
                    (base_x[x as usize], base_y[y as usize]),
                    &wx[x as usize],
                    &wy[y as usize],
                    exposure,
                );
                let kw = (kwx[x as usize] * kwy[y as usize]).clamp(0.0, 1.0);
                let cx = centre_x[x as usize]
                    .clamp(0, config.input_size.0 as i32 - 1) as u32;
                let pre_idx = (cy * config.input_size.0 + cx) as usize;
                let current_depth = self.pre_depth[pre_idx];
                let reactivity = self.pre_reactivity[pre_idx];
                if reactivity > 0.5 {
                    reactive_count += 1;
                }

                let mv_out = self.pre_motion[pre_idx];
                let hist_pos = (x as f32 + mv_out.0, y as f32 + mv_out.1);
                let hist_inside = hist_pos.0 >= 0.0
                    && hist_pos.0 <= (out_w - 1) as f32
                    && hist_pos.1 >= 0.0
                    && hist_pos.1 <= (out_h - 1) as f32;

                let (result, new_weight, alpha) = if use_history && hist_inside {
                    let hist_idx = nearest_texel(hist_pos, config.output_size);
                    let hist_color =
                        bilinear_sample(&self.history_color, config.output_size, hist_pos);
                    let hist_depth = self.history_depth[hist_idx];
                    let hist_samples = self.history_weight[hist_idx]
                        .min(config.max_history_samples);
                    let depth_conf = depth_confidence(current_depth, hist_depth, &config);
                    if depth_conf < 0.5 {
                        disoccluded += 1;
                    }
                    let (clamped, excess) = clamp_history(
                        hist_color,
                        self.pre_box_lo[pre_idx],
                        self.pre_box_hi[pre_idx],
                    );
                    let confidence =
                        depth_conf * (1.0 - reactivity) / (1.0 + excess);
                    // Sample-count-weighted blend: history counts
                    // for hist_samples * confidence samples, this
                    // frame for kw (its jittered sample weight).
                    let alpha = kw / (hist_samples * confidence + kw);
                    if confidence > 0.0 {
                        history_used += 1;
                    }
                    let mut result = [0.0f32; 3];
                    for k in 0..3 {
                        result[k] =
                            (clamped[k] * (1.0 - alpha) + current[k] * alpha).max(0.0);
                    }
                    let new_weight = (hist_samples * confidence + kw)
                        .min(config.max_history_samples);
                    (result, new_weight, alpha)
                } else {
                    if use_history && !hist_inside {
                        disoccluded += 1;
                    }
                    (current, kw, 1.0)
                };

                weight_sum += alpha as f64;
                self.scratch_color[idx] = result;
                self.scratch_weight[idx] = new_weight;
                self.scratch_depth[idx] = current_depth;
                self.output[idx] = [
                    result[0] * exposure,
                    result[1] * exposure,
                    result[2] * exposure,
                ];
            }
        }

        std::mem::swap(&mut self.history_color, &mut self.scratch_color);
        std::mem::swap(&mut self.history_weight, &mut self.scratch_weight);
        std::mem::swap(&mut self.history_depth, &mut self.scratch_depth);
        self.history_valid = true;
        self.prev_jitter = jitter;
        self.frames_processed += 1;

        let total = config.output_pixels() as f32;
        Ok(FrameStats {
            mean_current_weight: (weight_sum / total as f64) as f32,
            disoccluded_fraction: disoccluded as f32 / total,
            reactive_fraction: reactive_count as f32 / total,
            history_used_fraction: history_used as f32 / total,
            history_reset: !use_history,
        })
    }
}
