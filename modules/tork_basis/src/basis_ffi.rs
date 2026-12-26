//! Native Basis Universal encoder/transcoder binding — QUEUED.
//!
//! Honest status: this module is the reserved, feature-gated
//! (`basis-ffi`) home of the future FFI binding to the Basis
//! Universal library (Binomial LLC, Apache-2.0 — licence verified
//! in the TorkEngine registry; a NOTICE must ship with binaries
//! that link it). The binding is **not implemented yet**: no Basis
//! source is vendored, copied or reimplemented in this crate, and
//! every entry point below returns [`BasisError::CodecQueued`].
//!
//! What already works without it: the full KTX2 container layer,
//! ETC1S/UASTC detection, transcode-target planning, atlas packing
//! and mip-streaming hints. What needs this binding: actually
//! encoding RGBA -> ETC1S/UASTC at cook time, and transcoding
//! ETC1S/UASTC -> ASTC/BC7/ETC2/RGBA32 at load time.
//!
//! Planned shape when it lands (mirroring `tork_import`'s Assimp
//! backend): a pinned upstream Basis Universal release built
//! out-of-tree, `BASIS_LIB_DIR` pointing at the static library, a
//! `build.rs` link step, and thin `extern "C"` wrappers over the
//! transcoder API behind the types declared here.

use crate::error::{BasisError, Result};
use crate::format::GpuFormat;

/// Whether the native codec is available in this build. Always
/// `Queued` today; callers must handle it, never assume encoding.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CodecStatus {
    Queued,
    Available,
}

pub fn codec_status() -> CodecStatus {
    CodecStatus::Queued
}

/// Cook-time encode request (planned API surface).
#[derive(Clone, Copy, Debug)]
pub struct EncodeRequest {
    pub width: u32,
    pub height: u32,
    /// ETC1S (small files) vs UASTC (high quality).
    pub uastc: bool,
    pub srgb: bool,
    pub generate_mips: bool,
}

/// Encode RGBA8 pixels into a KTX2/Basis file. Queued: returns
/// [`BasisError::CodecQueued`] until the FFI binding lands.
pub fn encode_rgba8(_pixels: &[u8], _request: &EncodeRequest) -> Result<Vec<u8>> {
    Err(BasisError::CodecQueued)
}

/// Transcode one mip level of a parsed Basis KTX2 file into
/// `target` GPU blocks. Queued: returns
/// [`BasisError::CodecQueued`] until the FFI binding lands. Use
/// [`crate::transcode::plan`] today to pick and size the target.
pub fn transcode_level(
    _file: &crate::ktx2::Ktx2File,
    _level: u32,
    _target: GpuFormat,
) -> Result<Vec<u8>> {
    Err(BasisError::CodecQueued)
}
