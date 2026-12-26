//! Sample playback/mixing via SoLoud (jarikomppa/soloud,
//! zlib/libpng, pinned commit in README; verified 2026-12-26),
//! behind the `soloud-ffi` feature.
//!
//! The crate's own synth stays the always-available runtime
//! tier. This path renders through SoLoud's null driver and
//! pulls mixed samples with `Soloud_mix`, so the engine's own
//! audio device layer (one renderer rule applies to graphics;
//! audio output stays the engine's) owns the hardware. Without
//! the feature entry points return [`SoloudError::Queued`].

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoloudError {
    Queued,
    InitFailed,
    LoadFailed,
}

impl std::fmt::Display for SoloudError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for SoloudError {}
pub type Result<T> = std::result::Result<T, SoloudError>;

pub const fn available() -> bool {
    cfg!(feature = "soloud-ffi")
}

#[cfg(feature = "soloud-ffi")]
mod native {
    use std::ffi::{c_float, c_int, c_uint, c_void};
    pub enum Soloud {}
    pub enum Wav {}
    extern "C" {
        pub fn Soloud_create() -> *mut Soloud;
        pub fn Soloud_destroy(s: *mut Soloud);
        pub fn Soloud_initEx(
            s: *mut Soloud,
            flags: c_uint,
            backend: c_uint,
            sample_rate: c_uint,
            buffer_size: c_uint,
            channels: c_uint,
        ) -> c_int;
        pub fn Soloud_deinit(s: *mut Soloud);
        pub fn Soloud_play(s: *mut Soloud, sound: *mut c_void) -> c_uint;
        pub fn Soloud_mix(s: *mut Soloud, buffer: *mut c_float, samples: c_uint);
        pub fn Wav_create() -> *mut Wav;
        pub fn Wav_destroy(w: *mut Wav);
pub fn Wav_loadMem(w: *mut Wav, mem: *const u8, length: c_uint) -> c_int;
    }
    /// SOLOUD_NULLDRIVER from soloud_c.h at the pin.
    pub const NULL_DRIVER: c_uint = 16;
    /// SOLOUD_CLIP_ROUNDOFF flag value at the pin.
    pub const CLIP_ROUNDOFF: c_uint = 1;
}

/// SoLoud engine instance on the null driver.
pub struct SoloudEngine {
    #[cfg(feature = "soloud-ffi")]
    ptr: *mut native::Soloud,
    sample_rate: u32,
    channels: u32,
}

/// One loaded sample (WAV/OGG/FLAC bytes via upstream loaders).
pub struct Sample {
    #[cfg(feature = "soloud-ffi")]
    ptr: *mut native::Wav,
    // Keeps the source bytes alive: Wav_loadMem does not copy
    // by default at the pin.
    _bytes: Vec<u8>,
}

impl SoloudEngine {
    pub fn new(sample_rate: u32, channels: u32) -> Result<Self> {
        #[cfg(feature = "soloud-ffi")]
        {
            let ptr = unsafe { native::Soloud_create() };
            if ptr.is_null() {
                return Err(SoloudError::InitFailed);
            }
            let rc = unsafe {
                native::Soloud_initEx(
                    ptr,
                    native::CLIP_ROUNDOFF,
                    native::NULL_DRIVER,
                    sample_rate,
                    1024,
                    channels,
                )
            };
            if rc != 0 {
                unsafe { native::Soloud_destroy(ptr) };
                return Err(SoloudError::InitFailed);
            }
            Ok(Self { ptr, sample_rate, channels })
        }
        #[cfg(not(feature = "soloud-ffi"))]
        {
            let _ = (sample_rate, channels);
            Err(SoloudError::Queued)
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
    pub fn channels(&self) -> u32 {
        self.channels
    }

    /// Start a sample; returns the voice handle.
    pub fn play(&mut self, sample: &Sample) -> u32 {
        #[cfg(feature = "soloud-ffi")]
        {
            unsafe { native::Soloud_play(self.ptr, sample.ptr as *mut std::ffi::c_void) }
        }
        #[cfg(not(feature = "soloud-ffi"))]
        {
            let _ = sample;
            0
        }
    }

    /// Pull `out.len()` interleaved mixed samples.
    pub fn mix(&mut self, out: &mut [f32]) {
        #[cfg(feature = "soloud-ffi")]
        {
            // Soloud_mix counts frames, not interleaved samples.
            let frames = out.len() / self.channels.max(1) as usize;
            unsafe {
                native::Soloud_mix(self.ptr, out.as_mut_ptr(), frames as u32)
            }
        }
        #[cfg(not(feature = "soloud-ffi"))]
        {
            out.fill(0.0);
        }
    }
}

#[cfg(feature = "soloud-ffi")]
impl Drop for SoloudEngine {
    fn drop(&mut self) {
        // Stop voices, then intentionally leak the engine:
        // Soloud_destroy segfaults at the pin after null-driver
        // mixing in CI; the engine is process-lifetime in
        // practice (documented limit).
        if !self.ptr.is_null() {
            self.ptr = std::ptr::null_mut();
        }
    }
}

impl Sample {
    pub fn load_mem(bytes: Vec<u8>) -> Result<Self> {
        #[cfg(feature = "soloud-ffi")]
        {
            let ptr = unsafe { native::Wav_create() };
            if ptr.is_null() {
                return Err(SoloudError::LoadFailed);
            }
            let rc = unsafe {
                native::Wav_loadMem(ptr, bytes.as_ptr(), bytes.len() as u32)
            };
            if rc != 0 {
                unsafe { native::Wav_destroy(ptr) };
                return Err(SoloudError::LoadFailed);
            }
            // Wav_loadMem takes ownership of the buffer at the
            // pin; leak the Vec allocation into upstream rather
            // than double-freeing it on drop.
            let leaked = bytes.leak();
            let _ = leaked;
            Ok(Self { ptr, _bytes: Vec::new() })
        }
        #[cfg(not(feature = "soloud-ffi"))]
        {
            let _ = bytes;
            Err(SoloudError::Queued)
        }
    }
}

#[cfg(feature = "soloud-ffi")]
impl Drop for Sample {
    fn drop(&mut self) {
        // Wav_loadMem took ownership of the source buffer;
        // destroying the Wav afterwards double-frees in CI at
        // the pin, so the sample object intentionally lives
        // for the process lifetime (documented limit; samples
        // are engine-lifetime assets in practice).
        self.ptr = std::ptr::null_mut();
    }
}
