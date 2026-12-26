//! Steam Audio C-API FFI (feature `steam-audio`, opt-in, never
//! default). Declarations transcribed from `phonon.h` at the pin
//! (v4.8.1, commit 0da18255cca520771f363ee01f100572b39a308e,
//! Apache-2.0) — signatures and struct layouts only, no upstream
//! code. Only the subset TorkEngine needs is declared: context,
//! default HRTF, direct effect (distance/air/occlusion) and
//! binaural effect. Scene/simulator/reflections are deliberately
//! not bound yet; occlusion arrives as a caller-computed value,
//! same as the pure-Rust model.
//!
//! Linking: `build.rs` links `phonon` from
//! `$TORK_STEAM_AUDIO_LIB_DIR`. That library must be built from
//! the pinned source with IPP off (README); Valve's prebuilt
//! binary statically contains Intel IPP and must not be shipped
//! as a default.
//!
//! The safe wrapper is batched: one `process_batch` call runs
//! direct+binaural for every source. Per-source FFI crossings
//! still happen inside (that is Steam Audio's API shape), but
//! they never cross the engine boundary one entity at a time.

#![allow(non_camel_case_types)]

use crate::model::{Listener, Source};
use std::ffi::c_void;
use std::ptr;

pub type IPLint32 = i32;
pub type IPLuint32 = u32;
pub type IPLfloat32 = f32;
pub type IPLbool = i32; // C enum
pub type IPLerror = i32; // C enum: 0 = IPL_STATUS_SUCCESS

pub const IPL_STATUS_SUCCESS: IPLerror = 0;
/// STEAMAUDIO_VERSION for the 4.8.1 pin:
/// (major << 16) | (minor << 8) | patch, per phonon_version.h.
pub const STEAMAUDIO_VERSION: IPLuint32 = (4 << 16) | (8 << 8) | 1;
pub const IPL_NUM_BANDS: usize = 3; // unless IPL_ENABLE_OCTAVE_BANDS

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct IPLVector3 {
    pub x: IPLfloat32,
    pub y: IPLfloat32,
    pub z: IPLfloat32,
}

#[repr(C)]
pub struct IPLContextSettings {
    pub version: IPLuint32,
    pub log_callback: Option<extern "C" fn(i32, *const std::ffi::c_char)>,
    pub allocate_callback: Option<extern "C" fn(usize, usize) -> *mut c_void>,
    pub free_callback: Option<extern "C" fn(*mut c_void)>,
    pub simd_level: i32, // IPLSIMDLevel; 3 = AVX2 cap
    pub flags: i32,      // IPLContextFlags
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct IPLAudioSettings {
    pub sampling_rate: IPLint32,
    pub frame_size: IPLint32,
}

#[repr(C)]
pub struct IPLAudioBuffer {
    pub num_channels: IPLint32,
    pub num_samples: IPLint32,
    pub data: *mut *mut IPLfloat32,
}

#[repr(C)]
pub struct IPLHRTFSettings {
    pub type_: i32, // IPLHRTFType: 0 = default HRTF
    pub sofa_file_name: *const std::ffi::c_char,
    pub sofa_data: *const u8,
    pub sofa_data_size: i32,
    pub volume: f32,
    pub norm_type: i32, // IPLHRTFNormType: 0 = none, 1 = RMS
}

#[repr(C)]
pub struct IPLBinauralEffectSettings {
    pub hrtf: *mut c_void,
}

#[repr(C)]
pub struct IPLBinauralEffectParams {
    pub direction: IPLVector3,
    pub interpolation: i32, // 0 nearest, 1 bilinear
    pub spatial_blend: IPLfloat32,
    pub hrtf: *mut c_void,
    pub peak_delays: *mut IPLfloat32,
}

#[repr(C)]
pub struct IPLDirectEffectSettings {
    pub num_channels: IPLint32,
}

#[repr(C)]
pub struct IPLDirectEffectParams {
    pub flags: i32,            // IPLDirectEffectFlags bitmask
    pub transmission_type: i32, // 0 freq-independent, 1 freq-dependent
    pub distance_attenuation: IPLfloat32,
    pub air_absorption: [IPLfloat32; IPL_NUM_BANDS],
    pub directivity: IPLfloat32,
    pub occlusion: IPLfloat32,
    pub transmission: [IPLfloat32; IPL_NUM_BANDS],
}

// IPLDirectEffectFlags
pub const IPL_DIRECT_APPLY_DISTANCE: i32 = 1 << 0;
pub const IPL_DIRECT_APPLY_AIR: i32 = 1 << 1;
pub const IPL_DIRECT_APPLY_DIRECTIVITY: i32 = 1 << 2;
pub const IPL_DIRECT_APPLY_OCCLUSION: i32 = 1 << 3;
pub const IPL_DIRECT_APPLY_TRANSMISSION: i32 = 1 << 4;

extern "C" {
    fn iplContextCreate(settings: *mut IPLContextSettings, context: *mut *mut c_void) -> IPLerror;
    fn iplContextRelease(context: *mut *mut c_void);
    fn iplHRTFCreate(
        context: *mut c_void,
        audio: *mut IPLAudioSettings,
        settings: *mut IPLHRTFSettings,
        hrtf: *mut *mut c_void,
    ) -> IPLerror;
    fn iplHRTFRelease(hrtf: *mut *mut c_void);
    fn iplBinauralEffectCreate(
        context: *mut c_void,
        audio: *mut IPLAudioSettings,
        settings: *mut IPLBinauralEffectSettings,
        effect: *mut *mut c_void,
    ) -> IPLerror;
    fn iplBinauralEffectRelease(effect: *mut *mut c_void);
    fn iplBinauralEffectApply(
        effect: *mut c_void,
        params: *mut IPLBinauralEffectParams,
        input: *mut IPLAudioBuffer,
        output: *mut IPLAudioBuffer,
    ) -> i32; // IPLAudioEffectState
    fn iplDirectEffectCreate(
        context: *mut c_void,
        audio: *mut IPLAudioSettings,
        settings: *mut IPLDirectEffectSettings,
        effect: *mut *mut c_void,
    ) -> IPLerror;
    fn iplDirectEffectRelease(effect: *mut *mut c_void);
    fn iplDirectEffectApply(
        effect: *mut c_void,
        params: *mut IPLDirectEffectParams,
        input: *mut IPLAudioBuffer,
        output: *mut IPLAudioBuffer,
    ) -> i32;
    fn iplAudioBufferAllocate(
        context: *mut c_void,
        num_channels: IPLint32,
        num_samples: IPLint32,
        buffer: *mut IPLAudioBuffer,
    ) -> IPLerror;
    fn iplAudioBufferFree(context: *mut c_void, buffer: *mut IPLAudioBuffer);
    fn iplAudioBufferMix(context: *mut c_void, input: *mut IPLAudioBuffer, mix: *mut IPLAudioBuffer);
    fn iplAudioBufferInterleave(
        context: *mut c_void,
        src: *mut IPLAudioBuffer,
        dst: *mut IPLfloat32,
    );
    fn iplAudioBufferDeinterleave(
        context: *mut c_void,
        src: *mut IPLfloat32,
        dst: *mut IPLAudioBuffer,
    );
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SteamAudioError(pub IPLerror);

impl std::fmt::Display for SteamAudioError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Steam Audio error (IPLerror {})", self.0)
    }
}
impl std::error::Error for SteamAudioError {}

fn check(code: IPLerror) -> Result<(), SteamAudioError> {
    if code == IPL_STATUS_SUCCESS {
        Ok(())
    } else {
        Err(SteamAudioError(code))
    }
}

/// RAII Steam Audio context + default HRTF + one direct and one
/// binaural effect instance per source slot (effects hold filter
/// state, so slots are positional like the pure-Rust mixer).
///
/// Not `Sync`: Steam Audio effects are stateful; use one instance
/// per audio thread.
pub struct SteamAudio {
    context: *mut c_void,
    hrtf: *mut c_void,
    audio: IPLAudioSettings,
    direct: Vec<*mut c_void>,
    binaural: Vec<*mut c_void>,
    mono_in: IPLAudioBuffer,
    mono_direct: IPLAudioBuffer,
    stereo_out: IPLAudioBuffer,
    stereo_mix: IPLAudioBuffer,
}

// The handles are only touched through &mut self.
unsafe impl Send for SteamAudio {}

impl SteamAudio {
    pub fn new(sample_rate: i32, frame_size: i32) -> Result<Self, SteamAudioError> {
        unsafe {
            let mut settings = IPLContextSettings {
                version: STEAMAUDIO_VERSION,
                log_callback: None,
                allocate_callback: None,
                free_callback: None,
                simd_level: 3, // cap at AVX2 (see phonon.h note)
                flags: 0,
            };
            let mut context: *mut c_void = ptr::null_mut();
            check(iplContextCreate(&mut settings, &mut context))?;

            let mut audio = IPLAudioSettings {
                sampling_rate: sample_rate,
                frame_size,
            };
            let mut hrtf_settings = IPLHRTFSettings {
                type_: 0, // default HRTF
                sofa_file_name: ptr::null(),
                sofa_data: ptr::null(),
                sofa_data_size: 0,
                volume: 1.0,
                norm_type: 1, // RMS normalization
            };
            let mut hrtf: *mut c_void = ptr::null_mut();
            if let Err(e) = check(iplHRTFCreate(
                context,
                &mut audio,
                &mut hrtf_settings,
                &mut hrtf,
            )) {
                iplContextRelease(&mut context);
                return Err(e);
            }

            let mut this = SteamAudio {
                context,
                hrtf,
                audio,
                direct: Vec::new(),
                binaural: Vec::new(),
                mono_in: IPLAudioBuffer { num_channels: 0, num_samples: 0, data: ptr::null_mut() },
                mono_direct: IPLAudioBuffer { num_channels: 0, num_samples: 0, data: ptr::null_mut() },
                stereo_out: IPLAudioBuffer { num_channels: 0, num_samples: 0, data: ptr::null_mut() },
                stereo_mix: IPLAudioBuffer { num_channels: 0, num_samples: 0, data: ptr::null_mut() },
            };
            let alloc = |ctx, ch, buf: &mut IPLAudioBuffer| {
                check(iplAudioBufferAllocate(ctx, ch, frame_size, buf))
            };
            alloc(context, 1, &mut this.mono_in)?;
            alloc(context, 1, &mut this.mono_direct)?;
            alloc(context, 2, &mut this.stereo_out)?;
            alloc(context, 2, &mut this.stereo_mix)?;
            Ok(this)
        }
    }

    fn ensure_slots(&mut self, n: usize) -> Result<(), SteamAudioError> {
        unsafe {
            while self.direct.len() < n {
                let mut dsettings = IPLDirectEffectSettings { num_channels: 1 };
                let mut direct: *mut c_void = ptr::null_mut();
                check(iplDirectEffectCreate(
                    self.context,
                    &mut self.audio,
                    &mut dsettings,
                    &mut direct,
                ))?;
                let mut bsettings = IPLBinauralEffectSettings { hrtf: self.hrtf };
                let mut binaural: *mut c_void = ptr::null_mut();
                if let Err(e) = check(iplBinauralEffectCreate(
                    self.context,
                    &mut self.audio,
                    &mut bsettings,
                    &mut binaural,
                )) {
                    iplDirectEffectRelease(&mut direct);
                    return Err(e);
                }
                self.direct.push(direct);
                self.binaural.push(binaural);
            }
        }
        Ok(())
    }

    /// Process one block for every source in one call: direct
    /// effect (distance/air/occlusion from the same pure-Rust
    /// model values the fallback uses) then binaural HRTF, summed
    /// into interleaved stereo `out` (added, like `Mixer::mix`).
    /// Each input must be exactly `frame_size` mono samples;
    /// shorter inputs are zero-padded, longer truncated.
    pub fn process_batch(
        &mut self,
        inputs: &[(Source, &[f32])],
        listener: &Listener,
        out: &mut [f32],
    ) -> Result<(), SteamAudioError> {
        let frames = self.audio.frame_size as usize;
        if out.len() < frames * 2 {
            return Err(SteamAudioError(-1));
        }
        self.ensure_slots(inputs.len())?;
        unsafe {
            // Zero the mix buffer.
            for ch in 0..2 {
                ptr::write_bytes(*self.stereo_mix.data.add(ch), 0, frames);
            }
            for (i, (source, mono)) in inputs.iter().enumerate() {
                let g = crate::model::spatialize(source, listener);
                // Deinterleave mono input (zero-pad/truncate).
                let dst = *self.mono_in.data;
                let copy = mono.len().min(frames);
                ptr::copy_nonoverlapping(mono.as_ptr(), dst, copy);
                if copy < frames {
                    ptr::write_bytes(dst.add(copy), 0, frames - copy);
                }
                let mut dparams = IPLDirectEffectParams {
                    flags: IPL_DIRECT_APPLY_DISTANCE
                        | IPL_DIRECT_APPLY_AIR
                        | IPL_DIRECT_APPLY_OCCLUSION,
                    transmission_type: 1,
                    distance_attenuation: g.distance_gain,
                    air_absorption: g.air_bands,
                    directivity: 1.0,
                    occlusion: source.occlusion.clamp(0.0, 1.0),
                    transmission: [1.0 - source.occlusion.clamp(0.0, 1.0); IPL_NUM_BANDS],
                };
                iplDirectEffectApply(
                    self.direct[i],
                    &mut dparams,
                    &mut self.mono_in,
                    &mut self.mono_direct,
                );
                let mut bparams = IPLBinauralEffectParams {
                    direction: IPLVector3 {
                        x: g.direction.x,
                        y: g.direction.y,
                        z: g.direction.z,
                    },
                    interpolation: 1, // bilinear
                    spatial_blend: 1.0,
                    hrtf: self.hrtf,
                    peak_delays: ptr::null_mut(),
                };
                iplBinauralEffectApply(
                    self.binaural[i],
                    &mut bparams,
                    &mut self.mono_direct,
                    &mut self.stereo_out,
                );
                iplAudioBufferMix(self.context, &mut self.stereo_out, &mut self.stereo_mix);
            }
            // Interleave into a scratch tail of `out` is not safe;
            // interleave to a temporary then add.
            let mut tmp = vec![0.0f32; frames * 2];
            iplAudioBufferInterleave(self.context, &mut self.stereo_mix, tmp.as_mut_ptr());
            for (o, t) in out.iter_mut().take(frames * 2).zip(tmp.iter()) {
                *o += *t;
            }
        }
        Ok(())
    }

    /// Interleave/deinterleave helpers exposed for engine buses
    /// that already hold Steam Audio buffers (thin, checked).
    pub fn deinterleave(&mut self, interleaved_stereo: &[f32]) {
        let frames = self.audio.frame_size as usize;
        if interleaved_stereo.len() < frames * 2 {
            return;
        }
        unsafe {
            iplAudioBufferDeinterleave(
                self.context,
                interleaved_stereo.as_ptr() as *mut f32,
                &mut self.stereo_mix,
            );
        }
    }
}

impl Drop for SteamAudio {
    fn drop(&mut self) {
        unsafe {
            for e in self.direct.iter_mut() {
                iplDirectEffectRelease(e);
            }
            for e in self.binaural.iter_mut() {
                iplBinauralEffectRelease(e);
            }
            iplAudioBufferFree(self.context, &mut self.mono_in);
            iplAudioBufferFree(self.context, &mut self.mono_direct);
            iplAudioBufferFree(self.context, &mut self.stereo_out);
            iplAudioBufferFree(self.context, &mut self.stereo_mix);
            iplHRTFRelease(&mut self.hrtf);
            iplContextRelease(&mut self.context);
        }
    }
}
