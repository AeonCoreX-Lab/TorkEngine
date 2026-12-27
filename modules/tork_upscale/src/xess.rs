//! Intel XeSS: opt-in-only dispatch descriptor and loader boundary.
//!
//! Licence position, verified 2026-12-26 against the upstream
//! `intel/xess` repository (latest release v3.0.2, 2026-07-24):
//! XeSS is distributed **binary-only** under the **Intel
//! Simplified Software License (Version October 2022)** — use and
//! redistribution of the unmodified binary is permitted with
//! Intel's copyright notice and licence terms reproduced, no
//! reverse engineering/decompilation/disassembly, no modification,
//! no Intel endorsement, termination on breach. It is not open
//! source. Standing TorkEngine rule, enforced in code at three
//! layers: [`crate::Backend::default`] is FSR 3.1, a descriptor
//! selecting XeSS without `xess_opt_in_acknowledged` fails
//! validation, and [`XeSsDispatchDescriptor::from_pass`] refuses
//! to build without that acknowledgement. XeSS is never a default
//! and never required; the FSR path must always work without it.
//!
//! Because the SDK headers are Intel-copyrighted material under
//! that licence, this module does **not** copy or re-declare
//! Intel's struct layouts. It defines TorkEngine's own descriptor
//! (quality, sizes, jitter, reset, exposure/sharpness equivalents)
//! plus the dynamic-load symbol boundary: a native shim built by
//! the integrating project against headers it obtained from Intel
//! translates this descriptor into `xess_vk_init_params_t` /
//! `xess_vk_execute_params_t` and calls the symbols in
//! [`XESS_VK_SYMBOLS`]. Input resolution for a quality setting is
//! **queried from the SDK at runtime**
//! (`xessGetOptimalInputResolution`), never hard-coded here —
//! Intel does not publish stable per-mode ratios to bake in.
//!
//! Platform limit: Intel ships the XeSS Vulkan library for
//! Windows; there is no Linux/Android XeSS library to dispatch
//! to. On those platforms this descriptor validates and then
//! reports [`XeSsAvailability::NoLibraryForPlatform`] — the game
//! falls back to FSR 3.1. No XeSS GPU run is claimed anywhere in
//! this crate.

use crate::descriptor::{Backend, CompositorPassDescriptor, DescriptorError};
use crate::quality::QualityMode;

/// Latest upstream XeSS SDK release checked for the licence
/// position above. A pin for the integrating project to fetch —
/// the binary is never vendored in this repo.
pub const XESS_SDK_PIN: &str = "v3.0.2";
/// Licence name, for credits/notices in a shipped game. The full
/// Intel notice must ship beside the binary (see module docs).
pub const XESS_LICENCE: &str = "Intel Simplified Software License (Version October 2022)";

/// XeSS quality settings, by name. Numeric values are Intel's and
/// are resolved by the native shim against the SDK headers; this
/// enum deliberately carries no numbers to get wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XeSsQuality {
    UltraPerformance,
    Performance,
    Balanced,
    Quality,
    UltraQuality,
    UltraQualityPlus,
    NativeAa,
}

impl XeSsQuality {
    pub fn name(self) -> &'static str {
        match self {
            XeSsQuality::UltraPerformance => "ultra_performance",
            XeSsQuality::Performance => "performance",
            XeSsQuality::Balanced => "balanced",
            XeSsQuality::Quality => "quality",
            XeSsQuality::UltraQuality => "ultra_quality",
            XeSsQuality::UltraQualityPlus => "ultra_quality_plus",
            XeSsQuality::NativeAa => "native_aa",
        }
    }

    /// Nearest XeSS setting for an FSR quality mode, for projects
    /// offering both backends behind one settings entry. This is a
    /// naming correspondence only — actual input resolutions come
    /// from `xessGetOptimalInputResolution` at runtime and will
    /// differ from FSR's fixed ratios.
    pub fn from_fsr_mode(mode: QualityMode) -> Self {
        match mode {
            QualityMode::NativeAa => XeSsQuality::NativeAa,
            QualityMode::Quality => XeSsQuality::Quality,
            QualityMode::Balanced => XeSsQuality::Balanced,
            QualityMode::Performance => XeSsQuality::Performance,
            QualityMode::UltraPerformance => XeSsQuality::UltraPerformance,
        }
    }
}

/// Whether XeSS can dispatch on this platform at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XeSsAvailability {
    /// Windows: Intel ships `libxess.dll` with a Vulkan API. Still
    /// requires the per-project opt-in and the binary present.
    LibraryExistsOptInRequired,
    /// Linux/Android/macOS: no Intel XeSS library; use FSR 3.1.
    NoLibraryForPlatform,
}

/// Availability for the platform this code was compiled for.
pub fn availability() -> XeSsAvailability {
    if cfg!(windows) {
        XeSsAvailability::LibraryExistsOptInRequired
    } else {
        XeSsAvailability::NoLibraryForPlatform
    }
}

/// TorkEngine's own XeSS dispatch descriptor: everything the
/// native shim needs to fill Intel's init/execute params, in our
/// types. Built only from an explicitly opted-in descriptor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct XeSsDispatchDescriptor {
    pub quality: XeSsQuality,
    /// Display (output) size. Input size is queried from the SDK
    /// per quality setting, then must match `input_size` below
    /// (the shim checks; a mismatch recreates the context).
    pub output_size: (u32, u32),
    pub input_size: (u32, u32),
    pub jitter_offset: (f32, f32),
    pub motion_vector_scale: (f32, f32),
    pub reset_history: bool,
    /// Init flags the shim maps to `xess_init_flags_t` bits:
    /// HDR colour, inverted depth, responsive pixel mask (the
    /// reactive-mask equivalent). Kept as booleans so no Intel
    /// bit values are re-declared here.
    pub hdr: bool,
    pub depth_inverted: bool,
    pub responsive_mask: bool,
}

/// Why a XeSS descriptor could not be built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XeSsBuildError {
    Descriptor(DescriptorError),
    /// Backend is not XeSS (use the FSR builder instead).
    NotXeSsBackend,
    /// XeSS selected without the explicit opt-in acknowledgement.
    /// This is the "never a default" rule, in code.
    OptInNotAcknowledged,
}

impl From<DescriptorError> for XeSsBuildError {
    fn from(e: DescriptorError) -> Self {
        XeSsBuildError::Descriptor(e)
    }
}

impl XeSsDispatchDescriptor {
    pub fn from_pass(
        pass: &CompositorPassDescriptor,
        hdr: bool,
        responsive_mask: bool,
    ) -> Result<Self, XeSsBuildError> {
        if pass.backend != Backend::XeSs {
            return Err(XeSsBuildError::NotXeSsBackend);
        }
        if !pass.xess_opt_in_acknowledged {
            return Err(XeSsBuildError::OptInNotAcknowledged);
        }
        pass.validate()?;
        Ok(XeSsDispatchDescriptor {
            quality: XeSsQuality::from_fsr_mode(pass.quality),
            output_size: pass.output_size,
            input_size: pass.input_size,
            jitter_offset: pass.jitter_offset,
            motion_vector_scale: pass.params.motion_vector_scale,
            reset_history: pass.params.reset_history,
            hdr,
            depth_inverted: pass.params.depth.inverted,
            responsive_mask,
        })
    }
}

/// Vulkan entry points the native shim resolves from Intel's
/// library at runtime (names from Intel's public SDK
/// documentation). Dynamic loading only: nothing links XeSS at
/// build time, and a missing library is a clean FSR fallback,
/// never a load failure.
pub const XESS_VK_SYMBOLS: [&str; 9] = [
    "xessGetVersion",
    "xessVKGetRequiredInstanceExtensions",
    "xessVKGetRequiredDeviceExtensions",
    "xessVKGetRequiredDeviceFeatures",
    "xessVKCreateContext",
    "xessGetOptimalInputResolution",
    "xessVKInit",
    "xessVKExecute",
    "xessDestroyContext",
];
