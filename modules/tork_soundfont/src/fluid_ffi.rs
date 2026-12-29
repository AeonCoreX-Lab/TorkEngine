//! FluidSynth FFI (LGPL-2.1-or-later), behind `fluidsynth-ffi`.
//!
//! Dynamic linking only (build.rs); no FluidSynth code is copied
//! or statically embedded. Rendering pulls interleaved stereo
//! float samples into the engine's own audio layer — no audio
//! device driver is opened here. Without the feature, entry
//! points return [`FluidError::NotEnabled`].

use crate::{MidiEvent, Scheduler};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FluidError {
    /// Built without `fluidsynth-ffi` (the default).
    NotEnabled,
    InitFailed,
    SoundFontLoadFailed,
    RenderFailed,
}

impl std::fmt::Display for FluidError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for FluidError {}
pub type Result<T> = std::result::Result<T, FluidError>;

#[cfg(feature = "fluidsynth-ffi")]
mod native {
    use std::ffi::{c_char, c_double, c_int, c_void};
    pub enum Settings {}
    pub enum Synth {}
    extern "C" {
        pub fn new_fluid_settings() -> *mut Settings;
        pub fn delete_fluid_settings(s: *mut Settings);
        pub fn fluid_settings_setnum(s: *mut Settings, name: *const c_char, val: c_double) -> c_int;
        pub fn new_fluid_synth(s: *mut Settings) -> *mut Synth;
        pub fn delete_fluid_synth(s: *mut Synth);
        pub fn fluid_synth_sfload(s: *mut Synth, filename: *const c_char, reset_presets: c_int) -> c_int;
        pub fn fluid_synth_program_change(s: *mut Synth, chan: c_int, program: c_int) -> c_int;
        pub fn fluid_synth_noteon(s: *mut Synth, chan: c_int, key: c_int, vel: c_int) -> c_int;
        pub fn fluid_synth_noteoff(s: *mut Synth, chan: c_int, key: c_int) -> c_int;
        pub fn fluid_synth_write_float(
            s: *mut Synth,
            len: c_int,
            lbuf: *mut c_void,
            loff: c_int,
            lincr: c_int,
            rbuf: *mut c_void,
            roff: c_int,
            rincr: c_int,
        ) -> c_int;
        pub fn fluid_version_str() -> *const c_char;
    }
}

/// A FluidSynth instance rendering to memory (no audio device).
pub struct FluidSynth {
    #[cfg(feature = "fluidsynth-ffi")]
    settings: *mut native::Settings,
    #[cfg(feature = "fluidsynth-ffi")]
    synth: *mut native::Synth,
    sample_rate: u32,
}

// The synth is used from one thread at a time by the engine's
// audio layer; moving it between threads is safe, sharing is not
// exposed (all render methods take &mut self).
unsafe impl Send for FluidSynth {}

impl FluidSynth {
    pub fn new(sample_rate: u32) -> Result<Self> {
        #[cfg(feature = "fluidsynth-ffi")]
        {
            use std::ffi::CString;
            let settings = unsafe { native::new_fluid_settings() };
            if settings.is_null() {
                return Err(FluidError::InitFailed);
            }
            let key = CString::new("synth.sample-rate").unwrap();
            unsafe {
                native::fluid_settings_setnum(settings, key.as_ptr(), sample_rate as f64);
            }
            let synth = unsafe { native::new_fluid_synth(settings) };
            if synth.is_null() {
                unsafe { native::delete_fluid_settings(settings) };
                return Err(FluidError::InitFailed);
            }
            Ok(Self { settings, synth, sample_rate })
        }
        #[cfg(not(feature = "fluidsynth-ffi"))]
        {
            let _ = sample_rate;
            Err(FluidError::NotEnabled)
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Upstream version string, e.g. "2.3.4".
    pub fn version() -> Option<String> {
        #[cfg(feature = "fluidsynth-ffi")]
        {
            let ptr = unsafe { native::fluid_version_str() };
            if ptr.is_null() {
                return None;
            }
            Some(unsafe { std::ffi::CStr::from_ptr(ptr) }.to_string_lossy().into_owned())
        }
        #[cfg(not(feature = "fluidsynth-ffi"))]
        {
            None
        }
    }

    /// Load a .sf2 SoundFont; returns the SoundFont id.
    pub fn load_soundfont(&mut self, path: &Path) -> Result<i32> {
        #[cfg(feature = "fluidsynth-ffi")]
        {
            use std::ffi::CString;
            let cpath = CString::new(path.to_string_lossy().as_bytes())
                .map_err(|_| FluidError::SoundFontLoadFailed)?;
            let id = unsafe { native::fluid_synth_sfload(self.synth, cpath.as_ptr(), 1) };
            if id < 0 {
                return Err(FluidError::SoundFontLoadFailed);
            }
            Ok(id)
        }
        #[cfg(not(feature = "fluidsynth-ffi"))]
        {
            let _ = path;
            Err(FluidError::NotEnabled)
        }
    }

    pub fn apply(&mut self, event: MidiEvent) {
        #[cfg(feature = "fluidsynth-ffi")]
        unsafe {
            match event {
                MidiEvent::ProgramChange { channel, program } => {
                    native::fluid_synth_program_change(self.synth, channel as i32, program as i32);
                }
                MidiEvent::NoteOn { channel, key, velocity } => {
                    native::fluid_synth_noteon(self.synth, channel as i32, key as i32, velocity as i32);
                }
                MidiEvent::NoteOff { channel, key } => {
                    native::fluid_synth_noteoff(self.synth, channel as i32, key as i32);
                }
            }
        }
        #[cfg(not(feature = "fluidsynth-ffi"))]
        let _ = event;
    }

    /// Render `frames` stereo frames into interleaved `out`
    /// (length must be `frames * 2`).
    pub fn render(&mut self, out: &mut [f32]) -> Result<()> {
        #[cfg(feature = "fluidsynth-ffi")]
        {
            let frames = out.len() / 2;
            let rc = unsafe {
                native::fluid_synth_write_float(
                    self.synth,
                    frames as i32,
                    out.as_mut_ptr() as *mut std::ffi::c_void,
                    0,
                    2,
                    out.as_mut_ptr().add(1) as *mut std::ffi::c_void,
                    0,
                    2,
                )
            };
            if rc != 0 {
                return Err(FluidError::RenderFailed);
            }
            Ok(())
        }
        #[cfg(not(feature = "fluidsynth-ffi"))]
        {
            let _ = out;
            Err(FluidError::NotEnabled)
        }
    }

    /// Render a whole scheduled score plus `tail_frames` of
    /// release tail, applying events at their exact frames.
    pub fn render_score(&mut self, score: &Scheduler, tail_frames: u64) -> Result<Vec<f32>> {
        let total = score.end_frame().saturating_add(tail_frames) as usize;
        let mut out = vec![0.0f32; total * 2];
        let mut cursor = 0usize;
        for scheduled in score.ordered() {
            let at = (scheduled.at_frame as usize).min(total);
            if at > cursor {
                self.render(&mut out[cursor * 2..at * 2])?;
                cursor = at;
            }
            self.apply(scheduled.event);
        }
        if cursor < total {
            self.render(&mut out[cursor * 2..])?;
        }
        Ok(out)
    }
}

impl Drop for FluidSynth {
    fn drop(&mut self) {
        #[cfg(feature = "fluidsynth-ffi")]
        unsafe {
            native::delete_fluid_synth(self.synth);
            native::delete_fluid_settings(self.settings);
        }
    }
}
