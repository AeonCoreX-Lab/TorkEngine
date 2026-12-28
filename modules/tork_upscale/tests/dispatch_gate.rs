use tork_upscale::dispatch_gate::{
    evaluate, DeviceFacts, DispatchRequest, GateRefusal, GateWarning,
};
use tork_upscale::policy::{PlatformClass, UpscalePath};

fn request() -> DispatchRequest {
    DispatchRequest {
        mobile_sdk_opt_in: false,
        jitter_applied: true,
        output_size: (1920, 1080),
    }
}

#[test]
fn desktop_healthy_device_allows_sdk() {
    let decision = evaluate(&DeviceFacts::desktop_vulkan(), &request());
    assert!(decision.sdk_allowed());
    assert_eq!(decision.path, UpscalePath::FsrSdkTemporal);
    assert!(decision.refusal.is_none());
    assert!(decision.warnings.is_empty());
    assert!(!decision.jitter_must_be_zero);
}

#[test]
fn android_without_opt_in_falls_back_to_shader_pass() {
    let mut facts = DeviceFacts::desktop_vulkan();
    facts.platform = PlatformClass::Android;
    let decision = evaluate(&facts, &request());
    assert_eq!(decision.path, UpscalePath::ShaderUpscalePass);
    assert_eq!(
        decision.refusal,
        Some(GateRefusal::MobileWithoutOptIn {
            platform: PlatformClass::Android
        })
    );
    // With the explicit opt-in the same device may dispatch.
    let mut opted = request();
    opted.mobile_sdk_opt_in = true;
    assert!(evaluate(&facts, &opted).sdk_allowed());
}

#[test]
fn no_vulkan_and_old_vulkan_are_refused() {
    let mut facts = DeviceFacts::desktop_vulkan();
    facts.has_vulkan_device = false;
    assert_eq!(
        evaluate(&facts, &request()).refusal,
        Some(GateRefusal::NoVulkanDevice)
    );
    facts.has_vulkan_device = true;
    facts.vulkan_api = (1, 0);
    assert_eq!(
        evaluate(&facts, &request()).refusal,
        Some(GateRefusal::VulkanTooOld { api: (1, 0) })
    );
    // Unknown version warns but does not refuse: the context
    // creation result is the arbiter, and refusing on missing
    // telemetry would break devices that simply do not report.
    facts.vulkan_api = (0, 0);
    let decision = evaluate(&facts, &request());
    assert!(decision.sdk_allowed());
    assert!(decision
        .warnings
        .contains(&GateWarning::VulkanVersionUnknown));
}

#[test]
fn output_cap_and_zero_size_are_refused() {
    let mut facts = DeviceFacts::desktop_vulkan();
    facts.max_texture_dim = 4096;
    let mut big = request();
    big.output_size = (7680, 4320);
    assert!(matches!(
        evaluate(&facts, &big).refusal,
        Some(GateRefusal::OutputExceedsTextureCap { .. })
    ));
    let mut zero = request();
    zero.output_size = (0, 1080);
    assert_eq!(
        evaluate(&facts, &zero).refusal,
        Some(GateRefusal::ZeroOutputSize)
    );
}

#[test]
fn mobile_tile_gpu_facts_warn_but_dispatch_with_opt_in() {
    // Typical tile-based Android GPU shape: narrow subgroup, no
    // float16 storage reported. Allowed with opt-in, but every
    // risk is named for the run log / verification checklist.
    let facts = DeviceFacts {
        platform: PlatformClass::Android,
        has_vulkan_device: true,
        vulkan_api: (1, 1),
        subgroup_size: 16,
        float16_storage: false,
        max_texture_dim: 8192,
    };
    let mut req = request();
    req.mobile_sdk_opt_in = true;
    req.jitter_applied = false;
    req.output_size = (1600, 720);
    let decision = evaluate(&facts, &req);
    assert!(decision.sdk_allowed());
    assert!(decision
        .warnings
        .contains(&GateWarning::SubgroupNotWave64 { size: 16 }));
    assert!(decision.warnings.contains(&GateWarning::Float16Unavailable));
    assert!(decision.warnings.contains(&GateWarning::JitterNotApplied));
    assert!(decision.jitter_must_be_zero);
}

#[test]
fn refusal_and_warning_names_are_stable() {
    assert_eq!(GateRefusal::NoVulkanDevice.name(), "no_vulkan_device");
    assert_eq!(GateWarning::SubgroupUnknown.name(), "subgroup_unknown");
}
