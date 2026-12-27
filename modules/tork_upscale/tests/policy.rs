//! Platform policy matrix: 4 platform classes x 2 opt-in states.
//!
//! Desktop/console prefer the FSR 3.1 SDK temporal dispatch;
//! Android/other mobile default to the phone-verified shader
//! upscale pass and run the SDK only with an explicit opt-in.

use tork_upscale::policy::{
    check_selection, current_platform, decide, preferred_path, PlatformClass, PolicyError,
    UpscalePath,
};

const PLATFORMS: [PlatformClass; 4] = [
    PlatformClass::Desktop,
    PlatformClass::Console,
    PlatformClass::Android,
    PlatformClass::OtherMobile,
];

#[test]
fn full_platform_opt_in_matrix() {
    // (platform, sdk_opt_in, expected path, opt-in required?)
    let matrix = [
        (PlatformClass::Desktop, false, UpscalePath::FsrSdkTemporal, false),
        (PlatformClass::Desktop, true, UpscalePath::FsrSdkTemporal, false),
        (PlatformClass::Console, false, UpscalePath::FsrSdkTemporal, false),
        (PlatformClass::Console, true, UpscalePath::FsrSdkTemporal, false),
        (PlatformClass::Android, false, UpscalePath::ShaderUpscalePass, false),
        (PlatformClass::Android, true, UpscalePath::FsrSdkTemporal, true),
        (PlatformClass::OtherMobile, false, UpscalePath::ShaderUpscalePass, false),
        (PlatformClass::OtherMobile, true, UpscalePath::FsrSdkTemporal, true),
    ];
    assert_eq!(matrix.len(), PLATFORMS.len() * 2);
    for (platform, opt_in, expected_path, expected_required) in matrix {
        let decision = decide(platform, opt_in);
        assert_eq!(decision.platform, platform);
        assert_eq!(
            decision.path, expected_path,
            "{platform:?} opt_in={opt_in}"
        );
        assert_eq!(
            decision.sdk_opt_in_required, expected_required,
            "{platform:?} opt_in={opt_in}"
        );
        assert!(!decision.reason.is_empty());
        assert_eq!(preferred_path(platform, opt_in), expected_path);
        // Every decision the policy makes must pass its own check.
        assert_eq!(check_selection(platform, decision.path, opt_in), Ok(()));
    }
}

#[test]
fn sdk_on_mobile_without_opt_in_is_rejected_not_downgraded() {
    for platform in [PlatformClass::Android, PlatformClass::OtherMobile] {
        assert_eq!(
            check_selection(platform, UpscalePath::FsrSdkTemporal, false),
            Err(PolicyError::SdkOnMobileWithoutOptIn { platform })
        );
        // With the acknowledgement the same selection is allowed.
        assert_eq!(
            check_selection(platform, UpscalePath::FsrSdkTemporal, true),
            Ok(())
        );
    }
}

#[test]
fn shader_pass_is_allowed_everywhere_without_opt_in() {
    for platform in PLATFORMS {
        assert_eq!(
            check_selection(platform, UpscalePath::ShaderUpscalePass, false),
            Ok(())
        );
    }
}

#[test]
fn sdk_is_default_only_off_mobile() {
    assert!(PlatformClass::Desktop.sdk_allowed_by_default());
    assert!(PlatformClass::Console.sdk_allowed_by_default());
    assert!(!PlatformClass::Android.sdk_allowed_by_default());
    assert!(!PlatformClass::OtherMobile.sdk_allowed_by_default());
    assert!(!PlatformClass::Desktop.is_mobile());
    assert!(!PlatformClass::Console.is_mobile());
    assert!(PlatformClass::Android.is_mobile());
    assert!(PlatformClass::OtherMobile.is_mobile());
}

#[test]
fn opt_in_never_demotes_desktop_or_console() {
    // The flag only unlocks the SDK on mobile; it must not change
    // the desktop/console decision in either state.
    for platform in [PlatformClass::Desktop, PlatformClass::Console] {
        assert_eq!(decide(platform, false), decide(platform, true));
    }
}

#[test]
fn names_are_stable_and_distinct() {
    let platform_names: Vec<&str> = PLATFORMS.iter().map(|p| p.name()).collect();
    assert_eq!(
        platform_names,
        ["desktop", "console", "android", "other_mobile"]
    );
    assert_eq!(UpscalePath::FsrSdkTemporal.name(), "fsr_sdk_temporal");
    assert_eq!(UpscalePath::ShaderUpscalePass.name(), "shader_upscale_pass");
    assert!(UpscalePath::FsrSdkTemporal.is_sdk());
    assert!(!UpscalePath::ShaderUpscalePass.is_sdk());
}

#[test]
fn current_platform_matches_build_target() {
    let platform = current_platform();
    #[cfg(target_os = "android")]
    assert_eq!(platform, PlatformClass::Android);
    #[cfg(target_os = "ios")]
    assert_eq!(platform, PlatformClass::OtherMobile);
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    assert_eq!(platform, PlatformClass::Desktop);
    // Whatever this build is, its default decision is self-consistent.
    let decision = decide(platform, false);
    assert_eq!(check_selection(platform, decision.path, false), Ok(()));
}
