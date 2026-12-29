//! Faust build-time DSP: procedural ambience (leaves, water).
//!
//! Authoring sources are `dsp/leaves.dsp` and `dsp/water.dsp`
//! (own code, MIT). At cook/build time the Faust compiler
//! (GRAME, actively maintained — 2.95.5 in the roadmap audit)
//! translates them to the Rust in `src/faust_generated/`,
//! which is checked in so normal builds need no Faust
//! install and the runtime carries only the generated
//! sample loop: no interpreter, no allocation, no Faust
//! library. Regenerate with `tools/faust_codegen.sh`, or
//! enable the off-by-default `faust-codegen` feature to have
//! `build.rs` run `$FAUST` (default `faust`) at build time
//! and compile the fresh output instead of the checked-in
//! copy. The feature is never a default: budget phone builds
//! use the checked-in generated code.
//!
//! Licence position (verified, see `docs/chunk-d.md`): the
//! Faust compiler is LGPL-2.1-or-later, but its licence does
//! not apply to generated code — the generated code's licence
//! follows the input files (Faust FAQ). Our inputs are MIT
//! `.dsp` sources plus library functions declared STK-4.3
//! (MIT-style) in the generated metadata; the maths/platform
//! library headers are LGPL with the Faust exception that
//! expressly allows choosing the generated code's licence.
//! We do NOT copy a Faust architecture file (those are
//! GPL-3.0-or-later with exception): the small trait shim
//! below is own MIT code written to the generated code's
//! interface. If a future `.dsp` imports a GPL-declared
//! library function, that generated file becomes GPL — the
//! codegen script refuses such metadata (see the script).
//!
//! Honest limits: ambience is filtered-noise synthesis, not
//! recorded nature; two stereo channels are decorrelated
//! noise, not spatialised sources (that is
//! `tork_audio_spatial`'s job). The generated oscillator
//! wavetable is a 64K-entry static per DSP (256 KiB BSS),
//! filled once behind a `Once`.

#![allow(
    non_snake_case,
    non_camel_case_types,
    dead_code,
    unused_mut,
    unused_variables,
    static_mut_refs,
    unexpected_cfgs,
    non_upper_case_globals
)]

use std::sync::Once;

pub type F32 = f32;
pub type F64 = f64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParamIndex(pub i32);

pub trait Meta {
    fn declare(&mut self, key: &str, value: &str);
}

pub trait UI<T> {
    fn open_tab_box(&mut self, label: &str);
    fn open_horizontal_box(&mut self, label: &str);
    fn open_vertical_box(&mut self, label: &str);
    fn close_box(&mut self);
    fn add_button(&mut self, label: &str, param: ParamIndex);
    fn add_check_button(&mut self, label: &str, param: ParamIndex);
    fn add_vertical_slider(
        &mut self,
        label: &str,
        param: ParamIndex,
        init: T,
        min: T,
        max: T,
        step: T,
    );
    fn add_horizontal_slider(
        &mut self,
        label: &str,
        param: ParamIndex,
        init: T,
        min: T,
        max: T,
        step: T,
    );
    fn add_num_entry(&mut self, label: &str, param: ParamIndex, init: T, min: T, max: T, step: T);
    fn add_horizontal_bargraph(&mut self, label: &str, param: ParamIndex, min: T, max: T);
    fn add_vertical_bargraph(&mut self, label: &str, param: ParamIndex, min: T, max: T);
    fn declare(&mut self, param: Option<ParamIndex>, key: &str, value: &str);
}

/// The interface Faust's Rust backend generates against.
/// Own minimal definition (not the Faust architecture file).
pub trait FaustDsp {
    type T;
    fn new() -> Self
    where
        Self: Sized;
    fn metadata(&self, m: &mut dyn Meta);
    fn get_sample_rate(&self) -> i32;
    fn get_num_inputs(&self) -> i32;
    fn get_num_outputs(&self) -> i32;
    fn class_init(sample_rate: i32);
    fn instance_reset_params(&mut self);
    fn instance_clear(&mut self);
    fn instance_constants(&mut self, sample_rate: i32);
    fn instance_init(&mut self, sample_rate: i32);
    fn init(&mut self, sample_rate: i32);
    fn build_user_interface(&self, ui_interface: &mut dyn UI<Self::T>);
    fn build_user_interface_static(ui_interface: &mut dyn UI<Self::T>)
    where
        Self: Sized;
    fn get_param(&self, param: ParamIndex) -> Option<Self::T>;
    fn set_param(&mut self, param: ParamIndex, value: Self::T);
    fn compute(&mut self, count: i32, inputs: &[&[Self::T]], outputs: &mut [&mut [Self::T]]);
}

mod leaves_gen {
    use super::*;
    #[cfg(feature = "faust-codegen")]
    include!(concat!(env!("OUT_DIR"), "/leaves.rs"));
    #[cfg(not(feature = "faust-codegen"))]
    include!("faust_generated/leaves.rs");
}

mod water_gen {
    use super::*;
    #[cfg(feature = "faust-codegen")]
    include!(concat!(env!("OUT_DIR"), "/water.rs"));
    #[cfg(not(feature = "faust-codegen"))]
    include!("faust_generated/water.rs");
}

/// Collects slider name -> ParamIndex from a generated DSP,
/// so parameter wiring survives Faust version changes that
/// renumber parameters.
#[derive(Default)]
struct ParamMap {
    entries: Vec<(String, ParamIndex)>,
}

impl UI<f32> for ParamMap {
    fn open_tab_box(&mut self, _label: &str) {}
    fn open_horizontal_box(&mut self, _label: &str) {}
    fn open_vertical_box(&mut self, _label: &str) {}
    fn close_box(&mut self) {}
    fn add_button(&mut self, _label: &str, _param: ParamIndex) {}
    fn add_check_button(&mut self, _label: &str, _param: ParamIndex) {}
    fn add_vertical_slider(
        &mut self,
        label: &str,
        param: ParamIndex,
        _init: f32,
        _min: f32,
        _max: f32,
        _step: f32,
    ) {
        self.entries.push((label.to_string(), param));
    }
    fn add_horizontal_slider(
        &mut self,
        label: &str,
        param: ParamIndex,
        _init: f32,
        _min: f32,
        _max: f32,
        _step: f32,
    ) {
        self.entries.push((label.to_string(), param));
    }
    fn add_num_entry(
        &mut self,
        label: &str,
        param: ParamIndex,
        _init: f32,
        _min: f32,
        _max: f32,
        _step: f32,
    ) {
        self.entries.push((label.to_string(), param));
    }
    fn add_horizontal_bargraph(&mut self, _label: &str, _param: ParamIndex, _min: f32, _max: f32) {}
    fn add_vertical_bargraph(&mut self, _label: &str, _param: ParamIndex, _min: f32, _max: f32) {}
    fn declare(&mut self, _param: Option<ParamIndex>, _key: &str, _value: &str) {}
}

impl ParamMap {
    fn get(&self, name: &str) -> ParamIndex {
        self.entries
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, p)| *p)
            .unwrap_or(ParamIndex(-1))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AmbientParams {
    /// Wind strength 0..1 (leaves).
    pub wind: f32,
    /// Water flow 0..1 (stream/shore).
    pub flow: f32,
    pub leaves_level: f32,
    pub water_level: f32,
}

impl Default for AmbientParams {
    fn default() -> Self {
        Self {
            wind: 0.5,
            flow: 0.5,
            leaves_level: 0.8,
            water_level: 0.8,
        }
    }
}

static LEAVES_CLASS_INIT: Once = Once::new();
static WATER_CLASS_INIT: Once = Once::new();

/// Stereo procedural ambience: leaves + water, mixed.
/// Render-adds into interleaved stereo buffers; allocates
/// nothing after construction (scratch is preallocated and
/// grown only if a larger block than ever seen arrives).
pub struct AmbientSynth {
    leaves: leaves_gen::LeavesDsp,
    water: water_gen::WaterDsp,
    leaves_wind: ParamIndex,
    leaves_level: ParamIndex,
    water_flow: ParamIndex,
    water_level: ParamIndex,
    sample_rate: i32,
    scratch_l: Vec<f32>,
    scratch_r: Vec<f32>,
    scratch2_l: Vec<f32>,
    scratch2_r: Vec<f32>,
}

impl AmbientSynth {
    pub fn new(sample_rate: u32) -> Self {
        let sr = sample_rate.clamp(8_000, 192_000) as i32;
        LEAVES_CLASS_INIT.call_once(|| leaves_gen::LeavesDsp::class_init(sr));
        WATER_CLASS_INIT.call_once(|| water_gen::WaterDsp::class_init(sr));
        let mut leaves = leaves_gen::LeavesDsp::new();
        leaves.instance_init(sr);
        let mut water = water_gen::WaterDsp::new();
        water.instance_init(sr);
        let mut leaves_map = ParamMap::default();
        leaves.build_user_interface(&mut leaves_map);
        let mut water_map = ParamMap::default();
        water.build_user_interface(&mut water_map);
        Self {
            leaves_wind: leaves_map.get("wind"),
            leaves_level: leaves_map.get("level"),
            water_flow: water_map.get("flow"),
            water_level: water_map.get("level"),
            leaves,
            water,
            sample_rate: sr,
            scratch_l: Vec::new(),
            scratch_r: Vec::new(),
            scratch2_l: Vec::new(),
            scratch2_r: Vec::new(),
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate as u32
    }

    pub fn set_params(&mut self, params: &AmbientParams) {
        let clamp01 = |v: f32| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        self.leaves
            .set_param(self.leaves_wind, clamp01(params.wind));
        self.leaves
            .set_param(self.leaves_level, clamp01(params.leaves_level));
        self.water.set_param(self.water_flow, clamp01(params.flow));
        self.water
            .set_param(self.water_level, clamp01(params.water_level));
    }

    pub fn params(&self) -> AmbientParams {
        AmbientParams {
            wind: self.leaves.get_param(self.leaves_wind).unwrap_or(0.0),
            flow: self.water.get_param(self.water_flow).unwrap_or(0.0),
            leaves_level: self.leaves.get_param(self.leaves_level).unwrap_or(0.0),
            water_level: self.water.get_param(self.water_level).unwrap_or(0.0),
        }
    }

    /// Render-add `frames` interleaved stereo frames into
    /// `out` (length >= frames*2). Soft-clips the mix so
    /// full wind + full water cannot hard-clip downstream.
    pub fn render(&mut self, out: &mut [f32], frames: usize) {
        let frames = frames.min(out.len() / 2);
        if frames == 0 {
            return;
        }
        if self.scratch_l.len() < frames {
            self.scratch_l.resize(frames, 0.0);
            self.scratch_r.resize(frames, 0.0);
            self.scratch2_l.resize(frames, 0.0);
            self.scratch2_r.resize(frames, 0.0);
        }
        // Leaves into scratch, then water added on top.
        {
            let (l, r) = (&mut self.scratch_l[..frames], &mut self.scratch_r[..frames]);
            self.leaves.compute(frames as i32, &[], &mut [l, r]);
        }
        {
            let (l, r) = (
                &mut self.scratch2_l[..frames],
                &mut self.scratch2_r[..frames],
            );
            self.water.compute(frames as i32, &[], &mut [l, r]);
        }
        for i in 0..frames {
            let l = self.scratch_l[i] + self.scratch2_l[i];
            let r = self.scratch_r[i] + self.scratch2_r[i];
            out[i * 2] += soft_clip(l);
            out[i * 2 + 1] += soft_clip(r);
        }
    }
}

fn soft_clip(x: f32) -> f32 {
    // tanh approximation, exact enough for ambience bus.
    let x = x.clamp(-3.0, 3.0);
    x * (27.0 + x * x) / (27.0 + 9.0 * x * x)
}
