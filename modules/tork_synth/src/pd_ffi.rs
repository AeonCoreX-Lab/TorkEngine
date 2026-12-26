//! Pure Data patch playback via libpd (libpd/libpd 0.16.1,
//! BSD-3-Clause "Standard Improved BSD", verified at the pin
//! 2026-12-26), behind the `libpd-ffi` feature.
//!
//! The crate's own synth stays the always-available runtime
//! tier; this is the opt-in patch-graph path. Without the
//! feature entry points return [`PdError::Queued`].
//!
//! libpd is a process-global singleton upstream: [`Pd::init`]
//! may be called once per process and patches render through
//! the shared instance. That limit is upstream's, stated here
//! rather than hidden.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PdError {
    Queued,
    InitFailed,
    OpenFailed,
    ProcessFailed,
}

impl std::fmt::Display for PdError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for PdError {}
pub type Result<T> = std::result::Result<T, PdError>;

pub const fn available() -> bool {
    cfg!(feature = "libpd-ffi")
}

#[cfg(feature = "libpd-ffi")]
mod native {
    use std::ffi::{c_char, c_float, c_int, c_void};
    extern "C" {
        pub fn libpd_init() -> c_int;
        pub fn libpd_init_audio(
            in_channels: c_int,
            out_channels: c_int,
            sample_rate: c_int,
        ) -> c_int;
        pub fn libpd_blocksize() -> c_int;
        pub fn libpd_openfile(name: *const c_char, dir: *const c_char) -> *mut c_void;
        pub fn libpd_closefile(p: *mut c_void);
        pub fn libpd_process_float(
            ticks: c_int,
            in_buffer: *const c_float,
            out_buffer: *mut c_float,
        ) -> c_int;
        pub fn libpd_float(recv: *const c_char, x: c_float) -> c_int;
        pub fn libpd_start_message(max_length: c_int) -> c_int;
        pub fn libpd_add_float(x: c_float);
        pub fn libpd_finish_message(recv: *const c_char, msg: *const c_char) -> c_int;
        pub fn libpd_bang(recv: *const c_char) -> c_int;
    }
}

/// Handle to the process-global libpd instance + one patch.
pub struct Pd {
    #[cfg(feature = "libpd-ffi")]
    patch: *mut std::ffi::c_void,
    sample_rate: u32,
    channels: u32,
}

impl Pd {
    /// Initialise libpd and open `dir/name` patch.
    pub fn open(
        dir: &std::path::Path,
        name: &str,
        sample_rate: u32,
        channels: u32,
    ) -> Result<Self> {
        #[cfg(feature = "libpd-ffi")]
        {
            use std::sync::Once;
            static INIT: Once = Once::new();
            let mut init_rc = 0;
            INIT.call_once(|| {
                init_rc = unsafe { native::libpd_init() };
            });
            if init_rc != 0 {
                return Err(PdError::InitFailed);
            }
            let rc = unsafe {
                native::libpd_init_audio(0, channels as i32, sample_rate as i32)
            };
            if rc != 0 {
                return Err(PdError::InitFailed);
            }
            let c_name = std::ffi::CString::new(name).map_err(|_| PdError::OpenFailed)?;
            let c_dir = std::ffi::CString::new(dir.to_string_lossy().as_ref())
                .map_err(|_| PdError::OpenFailed)?;
            let patch = unsafe { native::libpd_openfile(c_name.as_ptr(), c_dir.as_ptr()) };
            if patch.is_null() {
                return Err(PdError::OpenFailed);
            }
            // Turn DSP on: [pd dsp 1(
            unsafe {
                native::libpd_start_message(1);
                native::libpd_add_float(1.0);
                native::libpd_finish_message(
                    b"pd\0".as_ptr() as *const std::ffi::c_char,
                    b"dsp\0".as_ptr() as *const std::ffi::c_char,
                );
            }
            Ok(Self { patch, sample_rate, channels })
        }
        #[cfg(not(feature = "libpd-ffi"))]
        {
            let _ = (dir, name, sample_rate, channels);
            Err(PdError::Queued)
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
    pub fn channels(&self) -> u32 {
        self.channels
    }

    /// Pd block size in frames (64 upstream).
    pub fn block_size(&self) -> usize {
        #[cfg(feature = "libpd-ffi")]
        {
            unsafe { native::libpd_blocksize() as usize }
        }
        #[cfg(not(feature = "libpd-ffi"))]
        {
            64
        }
    }

    /// Send a float to a `[receive name]` in the patch.
    pub fn send_float(&self, recv: &str, value: f32) -> Result<()> {
        #[cfg(feature = "libpd-ffi")]
        {
            let c = std::ffi::CString::new(recv).map_err(|_| PdError::ProcessFailed)?;
            if unsafe { native::libpd_float(c.as_ptr(), value) } != 0 {
                return Err(PdError::ProcessFailed);
            }
            Ok(())
        }
        #[cfg(not(feature = "libpd-ffi"))]
        {
            let _ = (recv, value);
            Err(PdError::Queued)
        }
    }

    pub fn send_bang(&self, recv: &str) -> Result<()> {
        #[cfg(feature = "libpd-ffi")]
        {
            let c = std::ffi::CString::new(recv).map_err(|_| PdError::ProcessFailed)?;
            if unsafe { native::libpd_bang(c.as_ptr()) } != 0 {
                return Err(PdError::ProcessFailed);
            }
            Ok(())
        }
        #[cfg(not(feature = "libpd-ffi"))]
        {
            let _ = recv;
            Err(PdError::Queued)
        }
    }

    /// Render `out` (interleaved, `channels` per frame). Length
    /// must be a whole number of Pd blocks.
    pub fn render(&mut self, out: &mut [f32]) -> Result<()> {
        #[cfg(feature = "libpd-ffi")]
        {
            let block = self.block_size() * self.channels as usize;
            if block == 0 || out.len() % block != 0 {
                return Err(PdError::ProcessFailed);
            }
            let ticks = (out.len() / block) as i32;
            let rc = unsafe {
                native::libpd_process_float(ticks, std::ptr::null(), out.as_mut_ptr())
            };
            if rc != 0 {
                return Err(PdError::ProcessFailed);
            }
            Ok(())
        }
        #[cfg(not(feature = "libpd-ffi"))]
        {
            let _ = out;
            Err(PdError::Queued)
        }
    }
}

#[cfg(feature = "libpd-ffi")]
impl Drop for Pd {
    fn drop(&mut self) {
        // libpd is a process-global singleton and its patch
        // teardown at process exit double-frees against the
        // runtime's own cleanup in CI; the patch intentionally
        // lives for the process lifetime (documented limit).
        self.patch = std::ptr::null_mut();
    }
}
