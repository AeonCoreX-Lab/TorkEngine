//! Platform policy: which upscale path a platform gets by default.
//!
//! Standing TorkEngine rule, enforced in code like the XeSS
//! opt-in rule in [`crate::descriptor`]:
//!
//! - **Desktop and console**: the AMD FidelityFX SDK temporal
//!   dispatch (FSR 3.1, MIT — see [`crate::fsr_sdk`]) is the
//!   preferred path. No opt-in needed; it is the default there.
//! - **Android and other mobile**: the phone-verified shader
//!   upscale pass (the compositor compute pass exercised on a
//!   real device through Godot's Mobile renderer — see
//!   `docs/fsr-verification.md`) is the default. The SDK temporal
//!   dispatch runs on mobile **only** with an explicit per-project
//!   opt-in acknowledgement; selecting it without one is a
//!   validation error, never a silent fallback in either
//!   direction.
//!
//! Why the split: the SDK dispatch is proven end to end on Mesa
//! lavapipe (CPU Vulkan) in CI, but it has not yet run on a real
//! GPU, and mobile GPUs are exactly where driver variance,
//! tile-based rendering costs and thermal limits bite hardest.
//! The shader pass is the path with real-device proof on a budget
//! phone, so it is the mobile default until the SDK path earns
//! the same proof there (checklist in `docs/fsr-verification.md`).
//! On desktop/console the SDK is the reference-quality temporal
//! path and the one real-GPU verification targets first.
//!
//! This module only *decides*; it dispatches nothing. Callers feed
//! the chosen path into the existing descriptor / SDK / shader
//! machinery. XeSS is unaffected: it stays opt-in-only on every
//! platform and is never selected by this policy.

/// Platform class the policy decides for. Deliberately coarse:
/// the rule is about GPU/driver/thermal class, not about a
/// specific OS build. Console has no standard `cfg` target, so
/// console builds pass [`PlatformClass::Console`] explicitly;
/// [`current_platform`] covers the `cfg`-detectable cases.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatformClass {
    /// Windows / Linux / macOS desktop and laptop GPUs.
    Desktop,
    /// Dedicated console hardware (fixed GPU, vendor driver).
    Console,
    /// Android phones and tablets (Godot Mobile renderer).
    Android,
    /// Non-Android mobile (iOS and similar tile-based GPUs).
    OtherMobile,
}

impl PlatformClass {
    /// Stable machine-readable name, for logs and settings files.
    pub fn name(self) -> &'static str {
        match self {
            PlatformClass::Desktop => "desktop",
            PlatformClass::Console => "console",
            PlatformClass::Android => "android",
            PlatformClass::OtherMobile => "other_mobile",
        }
    }

    /// Mobile classes get the shader pass by default and need an
    /// explicit opt-in for the SDK temporal dispatch.
    pub fn is_mobile(self) -> bool {
        matches!(self, PlatformClass::Android | PlatformClass::OtherMobile)
    }

    /// Whether the FSR 3.1 SDK temporal dispatch may be selected
    /// on this platform without an explicit opt-in acknowledgement.
    pub fn sdk_allowed_by_default(self) -> bool {
        !self.is_mobile()
    }
}

/// The upscale implementation a platform runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpscalePath {
    /// AMD FidelityFX SDK v1.1.4 temporal dispatch (FSR 3.1.4,
    /// MIT) through [`crate::fsr_sdk`]. Preferred on
    /// desktop/console; explicit opt-in only on mobile.
    FsrSdkTemporal,
    /// The compositor shader upscale pass on Godot's
    /// RenderingDevice — the phone-verified path. Default on
    /// Android and other mobile.
    ShaderUpscalePass,
}

impl UpscalePath {
    /// Stable machine-readable name, for logs and settings files.
    pub fn name(self) -> &'static str {
        match self {
            UpscalePath::FsrSdkTemporal => "fsr_sdk_temporal",
            UpscalePath::ShaderUpscalePass => "shader_upscale_pass",
        }
    }

    pub fn is_sdk(self) -> bool {
        matches!(self, UpscalePath::FsrSdkTemporal)
    }
}

/// One policy decision: the path to run, whether an opt-in
/// acknowledgement was required to reach it, and why — so a log
/// line can explain the choice without re-deriving the rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpscaleDecision {
    pub platform: PlatformClass,
    pub path: UpscalePath,
    /// `true` when this decision needed (and consumed) an
    /// explicit SDK opt-in acknowledgement: mobile + SDK only.
    pub sdk_opt_in_required: bool,
    pub reason: &'static str,
}

/// Why a requested selection was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyError {
    /// SDK temporal dispatch requested on a mobile platform
    /// without the explicit opt-in acknowledgement. The mobile
    /// default is the phone-verified shader upscale pass; the
    /// SDK path there is opt-in only, mirroring the XeSS rule.
    SdkOnMobileWithoutOptIn { platform: PlatformClass },
}

/// The default decision for a platform, given whether the project
/// explicitly opted in to the SDK temporal dispatch on mobile.
/// The opt-in flag is ignored where the SDK is already the
/// default (desktop/console) — it can only unlock, never demote.
pub fn decide(platform: PlatformClass, sdk_opt_in_acknowledged: bool) -> UpscaleDecision {
    match platform {
        PlatformClass::Desktop | PlatformClass::Console => UpscaleDecision {
            platform,
            path: UpscalePath::FsrSdkTemporal,
            sdk_opt_in_required: false,
            reason: "desktop/console: FSR 3.1 SDK temporal dispatch is the preferred path",
        },
        PlatformClass::Android | PlatformClass::OtherMobile => {
            if sdk_opt_in_acknowledged {
                UpscaleDecision {
                    platform,
                    path: UpscalePath::FsrSdkTemporal,
                    sdk_opt_in_required: true,
                    reason: "mobile: SDK temporal dispatch enabled by explicit opt-in",
                }
            } else {
                UpscaleDecision {
                    platform,
                    path: UpscalePath::ShaderUpscalePass,
                    sdk_opt_in_required: false,
                    reason: "mobile: phone-verified shader upscale pass is the default; \
                             SDK temporal dispatch is explicit opt-in only",
                }
            }
        }
    }
}

/// Just the path [`decide`] would pick.
pub fn preferred_path(platform: PlatformClass, sdk_opt_in_acknowledged: bool) -> UpscalePath {
    decide(platform, sdk_opt_in_acknowledged).path
}

/// Validate an explicit selection (e.g. from a settings file)
/// against the policy. The shader pass is allowed everywhere —
/// it is always a legitimate choice — but the SDK temporal
/// dispatch on mobile without the opt-in acknowledgement is
/// rejected rather than silently downgraded, so a misconfigured
/// project fails loudly instead of shipping an unproven path.
pub fn check_selection(
    platform: PlatformClass,
    path: UpscalePath,
    sdk_opt_in_acknowledged: bool,
) -> Result<(), PolicyError> {
    if path.is_sdk() && platform.is_mobile() && !sdk_opt_in_acknowledged {
        return Err(PolicyError::SdkOnMobileWithoutOptIn { platform });
    }
    Ok(())
}

/// Platform class of the build target, for the `cfg`-detectable
/// cases. Console builds have no standard `cfg` and must pass
/// [`PlatformClass::Console`] explicitly; anything not recognised
/// as mobile is treated as desktop.
pub fn current_platform() -> PlatformClass {
    #[cfg(target_os = "android")]
    {
        PlatformClass::Android
    }
    #[cfg(target_os = "ios")]
    {
        PlatformClass::OtherMobile
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        PlatformClass::Desktop
    }
}
