//! Real-device dispatch gate for the FSR 3.1 SDK temporal path.
//!
//! [`crate::policy`] decides which path a platform *prefers*.
//! This module decides whether the SDK dispatch may actually run
//! on the device in front of us, given the facts the renderer can
//! report (platform, Vulkan API version, subgroup size, 16-bit
//! support, texture dimension cap) and the project's opt-ins.
//! It exists because the SDK path is proven on Mesa lavapipe
//! (CPU Vulkan) and in-engine on lavapipe, but **not yet on a
//! real GPU** — Android hardware in particular varies in driver,
//! subgroup width and 16-bit support, and a failed or silently
//! wrong dispatch on a phone is worse than the phone-verified
//! shader pass. The gate therefore fails *toward* the shader
//! pass, with a machine-readable reason the harness logs and
//! surfaces in its stats, never silently and never by crashing.
//!
//! Hard gates (dispatch refused, shader pass runs):
//! - mobile platform without the explicit SDK opt-in
//!   (the [`crate::policy`] rule, re-checked here so a caller
//!   cannot bypass it by skipping the policy layer);
//! - no Vulkan device (Compatibility renderer / GLES);
//! - Vulkan API below 1.1 — the FidelityFX Vulkan backend's
//!   shader blobs use subgroup operations and 16-bit storage
//!   variants that assume a Vulkan 1.1+ device, and Godot's
//!   Mobile renderer itself targets Vulkan 1.1+ on Android;
//! - output size beyond the device texture dimension cap.
//!
//! Soft warnings (dispatch allowed, recorded for the run log):
//! - subgroup size unknown or not 64 — the backend forces a
//!   wave64 subgroup size at pipeline creation (see the blob
//!   generator notes in the crate README); on tile-based mobile
//!   GPUs with narrower native subgroups that can cost occupancy
//!   or fail pipeline creation on some drivers, which is exactly
//!   what the real-device checklist must measure;
//! - no `shaderFloat16` + 16-bit storage — the FP32 blob
//!   variants run instead (correct, slower, more bandwidth);
//! - jitter not applied to the camera projection — the dispatch
//!   must then receive a zero jitter offset (passing a Halton
//!   offset the projection never used makes the SDK accumulate
//!   samples at positions they were never rendered at).
//!
//! XeSS is not gated here because it is never selected here:
//! opt-in-only on every platform, untouched by this module.

use crate::policy::{check_selection, PlatformClass, UpscalePath};

/// Facts about the actual device, as reported by the renderer.
/// `0` / `false` means "not reported", which the gate treats
/// conservatively (warning, or refusal where noted).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceFacts {
    pub platform: PlatformClass,
    /// A Vulkan RenderingDevice exists (false = Compatibility).
    pub has_vulkan_device: bool,
    /// Vulkan API version `(major, minor)`; `(0, 0)` = unknown.
    pub vulkan_api: (u32, u32),
    /// Native subgroup (wave) size; 0 = unknown.
    pub subgroup_size: u32,
    /// `shaderFloat16` + 16-bit storage buffer access.
    pub float16_storage: bool,
    /// `maxImageDimension2D`; 0 = unknown (no cap applied).
    pub max_texture_dim: u32,
}

impl DeviceFacts {
    /// Desktop facts with everything reported healthy — the
    /// lavapipe CI shape. Real callers fill real values.
    pub fn desktop_vulkan() -> Self {
        Self {
            platform: PlatformClass::Desktop,
            has_vulkan_device: true,
            vulkan_api: (1, 3),
            subgroup_size: 64,
            float16_storage: true,
            max_texture_dim: 16384,
        }
    }
}

/// What the project asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DispatchRequest {
    /// Explicit per-project opt-in to SDK dispatch on mobile.
    pub mobile_sdk_opt_in: bool,
    /// The camera projection really is jittered by the offset
    /// that will be passed to the dispatch.
    pub jitter_applied: bool,
    pub output_size: (u32, u32),
}

/// Why the SDK dispatch was refused (shader pass runs instead).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateRefusal {
    MobileWithoutOptIn { platform: PlatformClass },
    NoVulkanDevice,
    VulkanTooOld { api: (u32, u32) },
    OutputExceedsTextureCap { output: (u32, u32), cap: u32 },
    ZeroOutputSize,
}

impl GateRefusal {
    pub fn name(self) -> &'static str {
        match self {
            GateRefusal::MobileWithoutOptIn { .. } => "mobile_without_opt_in",
            GateRefusal::NoVulkanDevice => "no_vulkan_device",
            GateRefusal::VulkanTooOld { .. } => "vulkan_too_old",
            GateRefusal::OutputExceedsTextureCap { .. } => "output_exceeds_texture_cap",
            GateRefusal::ZeroOutputSize => "zero_output_size",
        }
    }
}

/// Non-fatal facts the run log should carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateWarning {
    SubgroupUnknown,
    SubgroupNotWave64 { size: u32 },
    Float16Unavailable,
    JitterNotApplied,
    VulkanVersionUnknown,
}

impl GateWarning {
    pub fn name(self) -> &'static str {
        match self {
            GateWarning::SubgroupUnknown => "subgroup_unknown",
            GateWarning::SubgroupNotWave64 { .. } => "subgroup_not_wave64",
            GateWarning::Float16Unavailable => "float16_unavailable",
            GateWarning::JitterNotApplied => "jitter_not_applied",
            GateWarning::VulkanVersionUnknown => "vulkan_version_unknown",
        }
    }
}

/// The gate's verdict: which path runs, why not the SDK if
/// refused, and every warning that applies either way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateDecision {
    pub path: UpscalePath,
    pub refusal: Option<GateRefusal>,
    pub warnings: Vec<GateWarning>,
    /// Jitter offset the dispatch may receive: the caller's
    /// Halton offset only when the projection really used it.
    pub jitter_must_be_zero: bool,
}

impl GateDecision {
    pub fn sdk_allowed(&self) -> bool {
        self.path.is_sdk()
    }
}

/// Evaluate the gate. Pure and total: every input combination
/// yields a decision, and the shader pass is always a valid
/// outcome.
pub fn evaluate(facts: &DeviceFacts, request: &DispatchRequest) -> GateDecision {
    let mut warnings = Vec::new();
    if facts.subgroup_size == 0 {
        warnings.push(GateWarning::SubgroupUnknown);
    } else if facts.subgroup_size != 64 {
        warnings.push(GateWarning::SubgroupNotWave64 {
            size: facts.subgroup_size,
        });
    }
    if !facts.float16_storage {
        warnings.push(GateWarning::Float16Unavailable);
    }
    if !request.jitter_applied {
        warnings.push(GateWarning::JitterNotApplied);
    }
    if facts.vulkan_api == (0, 0) {
        warnings.push(GateWarning::VulkanVersionUnknown);
    }

    let refusal = if request.output_size.0 == 0 || request.output_size.1 == 0 {
        Some(GateRefusal::ZeroOutputSize)
    } else if check_selection(
        facts.platform,
        UpscalePath::FsrSdkTemporal,
        request.mobile_sdk_opt_in,
    )
    .is_err()
    {
        Some(GateRefusal::MobileWithoutOptIn {
            platform: facts.platform,
        })
    } else if !facts.has_vulkan_device {
        Some(GateRefusal::NoVulkanDevice)
    } else if facts.vulkan_api != (0, 0) && facts.vulkan_api < (1, 1) {
        Some(GateRefusal::VulkanTooOld {
            api: facts.vulkan_api,
        })
    } else if facts.max_texture_dim > 0
        && (request.output_size.0 > facts.max_texture_dim
            || request.output_size.1 > facts.max_texture_dim)
    {
        Some(GateRefusal::OutputExceedsTextureCap {
            output: request.output_size,
            cap: facts.max_texture_dim,
        })
    } else {
        None
    };

    GateDecision {
        path: if refusal.is_none() {
            UpscalePath::FsrSdkTemporal
        } else {
            UpscalePath::ShaderUpscalePass
        },
        refusal,
        warnings,
        jitter_must_be_zero: !request.jitter_applied,
    }
}
