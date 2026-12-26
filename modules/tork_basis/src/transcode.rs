//! Transcode-target selection: which GPU format a Basis payload
//! should become on a given device.
//!
//! This module only *plans* — it picks the target format and sizes
//! the output. Running the actual ETC1S/UASTC transcoder is the
//! native Basis library's job (queued FFI, see README); no codec is
//! reimplemented here.
//!
//! Preference ladder (quality per byte, then availability):
//! ASTC 4x4 where the GPU has it (most Android, Apple, newer
//! desktop), else BC7 on desktop-class BC support, else ETC2 (the
//! OpenGL ES 3.0 baseline), else uncompressed RGBA32. Older BC-only
//! devices without BC7 fall to BC3/BC1. Alpha is never dropped: an
//! alpha payload never selects an opaque-only format.

use crate::format::{GpuFormat, PayloadKind};
use crate::ktx2::Ktx2File;
use crate::mip;

/// GPU block-compression support, as probed from the graphics API
/// (Vulkan `textureCompression*` features / GLES extensions).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct GpuCaps {
    pub astc_ldr: bool,
    pub bc: bool,
    /// BC7 specifically (some BC devices only expose BC1-BC5).
    pub bc7: bool,
    pub etc2: bool,
}

impl GpuCaps {
    /// Typical modern Android phone (ASTC + ETC2, no BC).
    pub fn android_modern() -> GpuCaps {
        GpuCaps { astc_ldr: true, bc: false, bc7: false, etc2: true }
    }
    /// Older Android / ES 3.0 baseline (ETC2 only).
    pub fn android_legacy() -> GpuCaps {
        GpuCaps { astc_ldr: false, bc: false, bc7: false, etc2: true }
    }
    /// Desktop discrete/integrated GPU (BC + BC7, often ASTC too).
    pub fn desktop() -> GpuCaps {
        GpuCaps { astc_ldr: true, bc: true, bc7: true, etc2: false }
    }
    /// No block compression at all (software renderer, old WebGL1).
    pub fn none() -> GpuCaps {
        GpuCaps::default()
    }
}

/// Coarse platform classes for callers that cannot probe caps yet
/// (cook-time planning, store-page size estimates).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Platform {
    AndroidModern,
    AndroidLegacy,
    Desktop,
    /// Anything unknown: plan for the RGBA32 fallback so budgets hold.
    Unknown,
}

impl Platform {
    pub fn caps(self) -> GpuCaps {
        match self {
            Platform::AndroidModern => GpuCaps::android_modern(),
            Platform::AndroidLegacy => GpuCaps::android_legacy(),
            Platform::Desktop => GpuCaps::desktop(),
            Platform::Unknown => GpuCaps::none(),
        }
    }
}

/// Why a target was chosen — surfaced in logs so a fallback is never
/// silent.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TargetReason {
    /// Best format the GPU supports.
    Preferred,
    /// Preferred formats missing; older block format used.
    LegacyBlockFormat,
    /// No block compression: uncompressed fallback (4x the memory).
    UncompressedFallback,
    /// Payload is already a plain GPU format; no transcode needed.
    AlreadyNative,
}

/// A complete transcode plan for one texture on one device.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TranscodePlan {
    pub source: PayloadKind,
    pub target: GpuFormat,
    pub srgb: bool,
    pub reason: TargetReason,
    /// Per-level output byte sizes, largest first.
    pub level_bytes: Vec<u64>,
    /// Total GPU-resident bytes after transcoding.
    pub total_bytes: u64,
}

impl TranscodePlan {
    pub fn vk_format(&self) -> u32 {
        self.target.vk_format(self.srgb)
    }
    /// True when the plan needs the native Basis transcoder (queued
    /// FFI) rather than a plain upload / supercompression inflate.
    pub fn needs_basis_transcoder(&self) -> bool {
        self.source.is_basis()
    }
}

/// Pick the target format for a payload with/without alpha.
pub fn select_target(caps: GpuCaps, has_alpha: bool) -> (GpuFormat, TargetReason) {
    if caps.astc_ldr {
        return (GpuFormat::Astc4x4, TargetReason::Preferred);
    }
    if caps.bc && caps.bc7 {
        return (GpuFormat::Bc7, TargetReason::Preferred);
    }
    if caps.etc2 {
        return (
            if has_alpha { GpuFormat::Etc2Rgba } else { GpuFormat::Etc2Rgb },
            TargetReason::Preferred,
        );
    }
    if caps.bc {
        // BC1-BC5 era device: BC3 keeps alpha, BC1 is half the size.
        return (
            if has_alpha { GpuFormat::Bc3 } else { GpuFormat::Bc1Rgb },
            TargetReason::LegacyBlockFormat,
        );
    }
    (GpuFormat::Rgba32, TargetReason::UncompressedFallback)
}

/// Plan transcoding `file` for a device with `caps`.
pub fn plan(file: &Ktx2File, caps: GpuCaps) -> TranscodePlan {
    let source = file.payload_kind();
    let h = &file.header;
    let (target, reason) = if source == PayloadKind::Plain {
        match GpuFormat::from_vk_format(h.vk_format) {
            Some((f, _)) => (f, TargetReason::AlreadyNative),
            // Plain format outside our table: budget as RGBA32.
            None => (GpuFormat::Rgba32, TargetReason::UncompressedFallback),
        }
    } else {
        select_target(caps, file.has_alpha())
    };
    let level_bytes = mip::chain_bytes(
        target,
        h.pixel_width,
        h.pixel_height,
        h.pixel_depth,
        h.stored_layers(),
        h.face_count,
        h.stored_levels(),
    )
    .unwrap_or_default();
    let total_bytes = level_bytes.iter().sum();
    TranscodePlan {
        source,
        target,
        srgb: file.is_srgb(),
        reason,
        level_bytes,
        total_bytes,
    }
}

/// Plan for a coarse [`Platform`] (cook-time / budgeting use).
pub fn plan_for_platform(file: &Ktx2File, platform: Platform) -> TranscodePlan {
    plan(file, platform.caps())
}
