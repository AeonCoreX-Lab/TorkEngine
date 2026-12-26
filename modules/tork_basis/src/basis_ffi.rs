//! Native Basis Universal encoder/transcoder binding.
//!
//! With the `basis-ffi` feature, this links the real Basis
//! Universal codec (Binomial LLC, Apache-2.0, pinned tag in the
//! crate README) built from source, through our bridge
//! (`native/tork_basis_bridge.cpp`) over the upstream pure C
//! API (`bu_*` encoder / `bt_*` transcoder). No Basis codec
//! code is copied, vendored or reimplemented in this crate.
//! Without the feature, entry points return
//! [`BasisError::CodecQueued`] — explicit, never a silent
//! fallback to a fake encoder.

use crate::error::{BasisError, Result};
use crate::format::GpuFormat;

/// Whether the native codec is available in this build.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CodecStatus {
    Queued,
    Available,
}

pub fn codec_status() -> CodecStatus {
    if cfg!(feature = "basis-ffi") {
        CodecStatus::Available
    } else {
        CodecStatus::Queued
    }
}

/// Cook-time encode request.
#[derive(Clone, Copy, Debug)]
pub struct EncodeRequest {
    pub width: u32,
    pub height: u32,
    /// ETC1S (small files) vs UASTC (high quality).
    pub uastc: bool,
    pub srgb: bool,
    pub generate_mips: bool,
}

#[cfg(feature = "basis-ffi")]
mod native {
    use std::ffi::c_void;
    extern "C" {
        pub fn tork_basis_encode_rgba8(
            pixels: *const u8,
            width: u32,
            height: u32,
            uastc: i32,
            srgb: i32,
            generate_mips: i32,
            out: *mut *mut u8,
            out_len: *mut usize,
        ) -> i32;
        pub fn tork_basis_transcode_level(
            ktx2: *const u8,
            ktx2_len: usize,
            level: u32,
            target: i32,
            out: *mut *mut u8,
            out_len: *mut usize,
        ) -> i32;
        pub fn tork_basis_version() -> u32;
        pub fn tork_basis_free(ptr: *mut u8);
    }
    pub fn take_buffer(out: *mut u8, out_len: usize) -> Vec<u8> {
        if out.is_null() || out_len == 0 {
            return Vec::new();
        }
        let bytes = unsafe { std::slice::from_raw_parts(out, out_len) }.to_vec();
        unsafe { tork_basis_free(out) };
        let _ = std::ptr::null_mut::<c_void>();
        bytes
    }
}

/// Upstream codec version, when linked.
pub fn codec_version() -> Option<u32> {
    #[cfg(feature = "basis-ffi")]
    {
        Some(unsafe { native::tork_basis_version() })
    }
    #[cfg(not(feature = "basis-ffi"))]
    {
        None
    }
}

/// Encode RGBA8 pixels into a KTX2/Basis file (ETC1S or UASTC
/// per the request). Feature off: [`BasisError::CodecQueued`].
pub fn encode_rgba8(pixels: &[u8], request: &EncodeRequest) -> Result<Vec<u8>> {
    #[cfg(not(feature = "basis-ffi"))]
    {
        let _ = (pixels, request);
        Err(BasisError::CodecQueued)
    }
    #[cfg(feature = "basis-ffi")]
    {
        let expected = (request.width as usize)
            .checked_mul(request.height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or(BasisError::CodecFailed("image size overflow"))?;
        if pixels.len() < expected || request.width == 0 || request.height == 0 {
            return Err(BasisError::CodecFailed("pixel buffer too small"));
        }
        let mut out: *mut u8 = std::ptr::null_mut();
        let mut out_len: usize = 0;
        let rc = unsafe {
            native::tork_basis_encode_rgba8(
                pixels.as_ptr(),
                request.width,
                request.height,
                request.uastc as i32,
                request.srgb as i32,
                request.generate_mips as i32,
                &mut out,
                &mut out_len,
            )
        };
        if rc != 0 {
            return Err(BasisError::CodecFailed("native encode failed"));
        }
        Ok(native::take_buffer(out, out_len))
    }
}

/// Transcode one mip level of a parsed Basis KTX2 file into
/// `target` GPU blocks. Feature off:
/// [`BasisError::CodecQueued`]. `Etc2Rgb` has no transcoder
/// target format upstream and fails explicitly.
pub fn transcode_level(
    file: &crate::ktx2::Ktx2File,
    level: u32,
    target: GpuFormat,
) -> Result<Vec<u8>> {
    #[cfg(not(feature = "basis-ffi"))]
    {
        let _ = (file, level, target);
        Err(BasisError::CodecQueued)
    }
    #[cfg(feature = "basis-ffi")]
    {
        // basist::transcoder_texture_format values (pinned header).
        let tf: i32 = match target {
            GpuFormat::Etc2Rgba => 1,
            GpuFormat::Bc1Rgb => 2,
            GpuFormat::Bc3 => 3,
            GpuFormat::Bc7 => 6,
            GpuFormat::Astc4x4 => 10,
            GpuFormat::Rgba32 => 13,
            GpuFormat::Etc2Rgb => {
                return Err(BasisError::CodecFailed(
                    "no ETC2-RGB transcoder target upstream",
                ))
            }
        };
        let bytes = file.to_bytes()?;
        let mut out: *mut u8 = std::ptr::null_mut();
        let mut out_len: usize = 0;
        let rc = unsafe {
            native::tork_basis_transcode_level(
                bytes.as_ptr(),
                bytes.len(),
                level,
                tf,
                &mut out,
                &mut out_len,
            )
        };
        if rc != 0 {
            return Err(BasisError::CodecFailed("native transcode failed"));
        }
        Ok(native::take_buffer(out, out_len))
    }
}
