//! FSR 3.1 SDK dispatch + XeSS descriptor tests.
//!
//! Layout numbers mirror the pinned FidelityFX SDK v1.1.4
//! headers under the SDK's designed wide-char ABI
//! (wchar_t = 2 bytes; Linux builds use -fshort-wchar):
//! FfxResource 176, FfxInterface 232, ContextDescription 264,
//! DispatchDescription 1840 with output at 1592 / flags at
//! 1836, context 512 KiB. No GPU is touched.

use std::ffi::c_void;
use std::mem::{offset_of, size_of};
use tork_upscale::descriptor::Backend;
use tork_upscale::fsr_sdk::{
    context_description, dispatch_description, init_flags, quality_mode_value,
    DispatchBuildError, FfxContext, FfxContextDescription, FfxDispatchDescription,
    FfxInterface, FfxResource, FsrResources, SDK_PIN, SDK_SYMBOLS, UPSCALER_VERSION,
};
use tork_upscale::params::Exposure;
use tork_upscale::xess::{
    availability, XeSsAvailability, XeSsBuildError, XeSsDispatchDescriptor, XeSsQuality,
    XESS_LICENCE, XESS_SDK_PIN, XESS_VK_SYMBOLS,
};
use tork_upscale::{CompositorPassDescriptor, QualityMode};

fn dummy_resource() -> FfxResource {
    let mut res = FfxResource::null();
    res.resource = 0x1000usize as *mut c_void;
    res
}

fn resources() -> FsrResources {
    FsrResources {
        command_list: 0x2000usize as *mut c_void,
        color: dummy_resource(),
        depth: dummy_resource(),
        motion_vectors: dummy_resource(),
        exposure: FfxResource::null(),
        reactive: dummy_resource(),
        transparency_and_composition: FfxResource::null(),
        dilated_depth: dummy_resource(),
        dilated_motion_vectors: dummy_resource(),
        reconstructed_prev_nearest_depth: dummy_resource(),
        output: dummy_resource(),
    }
}

#[test]
fn sdk_pin_is_fsr_3_1_4() {
    assert_eq!(SDK_PIN, "v1.1.4");
    assert_eq!(UPSCALER_VERSION, (3, 1, 4));
    assert!(SDK_SYMBOLS.contains(&"ffxFsr3UpscalerContextDispatch"));
    assert!(SDK_SYMBOLS.contains(&"ffxGetInterfaceVK"));
}

#[test]
fn ffi_layouts_match_pinned_sdk_headers() {
    assert_eq!(size_of::<FfxResource>(), 176);
    assert_eq!(size_of::<FfxInterface>(), 232);
    assert_eq!(size_of::<FfxContextDescription>(), 264);
    assert_eq!(offset_of!(FfxContextDescription, flags), 0);
    assert_eq!(offset_of!(FfxContextDescription, max_render_size), 4);
    assert_eq!(offset_of!(FfxContextDescription, max_upscale_size), 12);
    assert_eq!(offset_of!(FfxContextDescription, fp_message), 24);
    assert_eq!(offset_of!(FfxContextDescription, backend_interface), 32);

    assert_eq!(size_of::<FfxDispatchDescription>(), 1840);
    assert_eq!(offset_of!(FfxDispatchDescription, command_list), 0);
    assert_eq!(offset_of!(FfxDispatchDescription, color), 8);
    assert_eq!(offset_of!(FfxDispatchDescription, depth), 184);
    assert_eq!(offset_of!(FfxDispatchDescription, motion_vectors), 360);
    assert_eq!(offset_of!(FfxDispatchDescription, exposure), 536);
    assert_eq!(offset_of!(FfxDispatchDescription, reactive), 712);
    assert_eq!(
        offset_of!(FfxDispatchDescription, transparency_and_composition),
        888
    );
    assert_eq!(offset_of!(FfxDispatchDescription, output), 1592);
    assert_eq!(offset_of!(FfxDispatchDescription, jitter_offset), 1768);
    assert_eq!(offset_of!(FfxDispatchDescription, render_size), 1784);
    assert_eq!(offset_of!(FfxDispatchDescription, upscale_size), 1792);
    assert_eq!(offset_of!(FfxDispatchDescription, enable_sharpening), 1800);
    assert_eq!(offset_of!(FfxDispatchDescription, sharpness), 1804);
    assert_eq!(offset_of!(FfxDispatchDescription, frame_time_delta_ms), 1808);
    assert_eq!(offset_of!(FfxDispatchDescription, pre_exposure), 1812);
    assert_eq!(offset_of!(FfxDispatchDescription, reset), 1816);
    assert_eq!(offset_of!(FfxDispatchDescription, camera_near), 1820);
    assert_eq!(offset_of!(FfxDispatchDescription, camera_far), 1824);
    assert_eq!(
        offset_of!(FfxDispatchDescription, camera_fov_angle_vertical),
        1828
    );
    assert_eq!(offset_of!(FfxDispatchDescription, flags), 1836);

    assert_eq!(size_of::<FfxContext>(), 512 * 1024);
    let ctx = FfxContext::boxed_zeroed();
    assert!(ctx.data.iter().all(|w| *w == 0));
}

#[test]
fn quality_mode_values_match_sdk_enum() {
    assert_eq!(quality_mode_value(QualityMode::NativeAa), 0);
    assert_eq!(quality_mode_value(QualityMode::Quality), 1);
    assert_eq!(quality_mode_value(QualityMode::Balanced), 2);
    assert_eq!(quality_mode_value(QualityMode::Performance), 3);
    assert_eq!(quality_mode_value(QualityMode::UltraPerformance), 4);
}

#[test]
fn context_description_flags_from_descriptor() {
    // Defaults: reverse-Z depth, auto exposure.
    let pass = CompositorPassDescriptor::for_quality(QualityMode::Quality, (1920, 1080));
    let desc = context_description(&pass, FfxInterface::zeroed(), true, true, false).unwrap();
    assert_eq!(
        desc.flags,
        init_flags::HIGH_DYNAMIC_RANGE
            | init_flags::DYNAMIC_RESOLUTION
            | init_flags::DEPTH_INVERTED
            | init_flags::AUTO_EXPOSURE
    );
    assert_eq!(desc.max_render_size.width, 1920);
    assert_eq!(desc.max_upscale_size.height, 1080);
    assert!(desc.fp_message.is_none());

    // Infinite far + manual exposure + debug checking.
    let mut pass = CompositorPassDescriptor::for_quality(QualityMode::Quality, (1920, 1080));
    pass.params.depth.infinite_far = true;
    pass.params.exposure = Exposure::Manual(1.5);
    let desc = context_description(&pass, FfxInterface::zeroed(), false, false, true).unwrap();
    assert_eq!(
        desc.flags,
        init_flags::DEPTH_INVERTED | init_flags::DEPTH_INFINITE | init_flags::DEBUG_CHECKING
    );

    // XeSS descriptor must not build an FSR context.
    let mut pass = CompositorPassDescriptor::for_quality(QualityMode::Quality, (1920, 1080));
    pass.backend = Backend::XeSs;
    pass.xess_opt_in_acknowledged = true;
    assert_eq!(
        context_description(&pass, FfxInterface::zeroed(), false, false, false).err(),
        Some(DispatchBuildError::NotFsrBackend)
    );
}

#[test]
fn dispatch_description_fills_every_field_from_descriptor() {
    let mut pass = CompositorPassDescriptor::for_quality(QualityMode::Quality, (1920, 1080));
    pass.jitter_offset = (0.25, -0.125);
    pass.params.motion_vector_scale = (1280.0, 720.0);
    pass.params.sharpness = 0.5;
    pass.params.reset_history = true;
    pass.params.camera_fov_y_degrees = 60.0;
    let desc = dispatch_description(&pass, &resources(), 16.6, 1.0).unwrap();

    assert_eq!(desc.render_size.width, 1280);
    assert_eq!(desc.render_size.height, 720);
    assert_eq!(desc.upscale_size.width, 1920);
    assert_eq!(desc.upscale_size.height, 1080);
    assert_eq!(desc.jitter_offset.x, 0.25);
    assert_eq!(desc.jitter_offset.y, -0.125);
    assert_eq!(desc.motion_vector_scale.x, 1280.0);
    assert!(desc.enable_sharpening);
    assert_eq!(desc.sharpness, 0.5);
    assert_eq!(desc.frame_time_delta_ms, 16.6);
    assert_eq!(desc.pre_exposure, 1.0); // auto exposure
    assert!(desc.reset);
    assert_eq!(desc.camera_near, pass.params.depth.near);
    assert_eq!(desc.camera_far, pass.params.depth.far);
    // Degrees in our params, radians in the SDK struct.
    assert!((desc.camera_fov_angle_vertical - 60.0f32.to_radians()).abs() < 1e-6);
    assert_eq!(desc.view_space_to_meters_factor, 1.0);
    assert_eq!(desc.flags, 0);
    // Optional inputs pass through; the shared resources are
    // required application allocations and pass through too.
    assert!(desc.exposure.is_null());
    assert!(!desc.reactive.is_null());
    assert!(!desc.dilated_depth.is_null());
    assert!(!desc.dilated_motion_vectors.is_null());
    assert!(!desc.reconstructed_prev_nearest_depth.is_null());

    // Zero sharpness disables the RCAS pass in the SDK.
    pass.params.sharpness = 0.0;
    let desc = dispatch_description(&pass, &resources(), 16.6, 1.0).unwrap();
    assert!(!desc.enable_sharpening);

    // Manual exposure becomes pre-exposure.
    pass.params.exposure = Exposure::Manual(2.0);
    let desc = dispatch_description(&pass, &resources(), 16.6, 1.0).unwrap();
    assert_eq!(desc.pre_exposure, 2.0);
}

#[test]
fn dispatch_builder_rejects_missing_resources_and_bad_scalars() {
    let pass = CompositorPassDescriptor::for_quality(QualityMode::Quality, (1920, 1080));

    let mut res = resources();
    res.color = FfxResource::null();
    assert_eq!(
        dispatch_description(&pass, &res, 16.6, 1.0).err(),
        Some(DispatchBuildError::MissingResource("color"))
    );
    let mut res = resources();
    res.command_list = std::ptr::null_mut();
    assert_eq!(
        dispatch_description(&pass, &res, 16.6, 1.0).err(),
        Some(DispatchBuildError::MissingResource("command_list"))
    );
    assert_eq!(
        dispatch_description(&pass, &resources(), 0.0, 1.0).err(),
        Some(DispatchBuildError::BadFrameTime)
    );
    assert_eq!(
        dispatch_description(&pass, &resources(), f32::NAN, 1.0).err(),
        Some(DispatchBuildError::BadFrameTime)
    );
    assert_eq!(
        dispatch_description(&pass, &resources(), 16.6, -1.0).err(),
        Some(DispatchBuildError::BadViewSpaceFactor)
    );

    // XeSS descriptor through the FSR builder: refused.
    let mut pass = CompositorPassDescriptor::for_quality(QualityMode::Quality, (1920, 1080));
    pass.backend = Backend::XeSs;
    pass.xess_opt_in_acknowledged = true;
    assert_eq!(
        dispatch_description(&pass, &resources(), 16.6, 1.0).err(),
        Some(DispatchBuildError::NotFsrBackend)
    );
}

#[test]
fn xess_is_opt_in_only_and_never_default() {
    assert_eq!(Backend::default(), Backend::Fsr31);
    assert_eq!(XESS_SDK_PIN, "v3.0.2");
    assert!(XESS_LICENCE.contains("Intel Simplified Software License"));
    assert!(XESS_VK_SYMBOLS.contains(&"xessVKExecute"));
    assert!(XESS_VK_SYMBOLS.contains(&"xessGetOptimalInputResolution"));

    // FSR descriptor through the XeSS builder: refused.
    let pass = CompositorPassDescriptor::for_quality(QualityMode::Quality, (1920, 1080));
    assert_eq!(
        XeSsDispatchDescriptor::from_pass(&pass, true, false).err(),
        Some(XeSsBuildError::NotXeSsBackend)
    );

    // XeSS without opt-in: refused at this layer too.
    let mut pass = CompositorPassDescriptor::for_quality(QualityMode::Balanced, (2560, 1440));
    pass.backend = Backend::XeSs;
    assert_eq!(
        XeSsDispatchDescriptor::from_pass(&pass, true, false).err(),
        Some(XeSsBuildError::OptInNotAcknowledged)
    );

    // Explicit opt-in builds, with the naming correspondence.
    pass.xess_opt_in_acknowledged = true;
    pass.jitter_offset = (-0.25, 0.25);
    let desc = XeSsDispatchDescriptor::from_pass(&pass, true, true).unwrap();
    assert_eq!(desc.quality, XeSsQuality::Balanced);
    assert_eq!(desc.output_size, (2560, 1440));
    assert_eq!(desc.input_size, pass.input_size);
    assert_eq!(desc.jitter_offset, (-0.25, 0.25));
    assert!(desc.hdr && desc.depth_inverted && desc.responsive_mask);

    // Availability is honest per platform.
    if cfg!(windows) {
        assert_eq!(availability(), XeSsAvailability::LibraryExistsOptInRequired);
    } else {
        assert_eq!(availability(), XeSsAvailability::NoLibraryForPlatform);
    }
}

#[test]
fn xess_quality_names_and_fsr_correspondence() {
    assert_eq!(XeSsQuality::UltraQualityPlus.name(), "ultra_quality_plus");
    assert_eq!(
        XeSsQuality::from_fsr_mode(QualityMode::NativeAa),
        XeSsQuality::NativeAa
    );
    assert_eq!(
        XeSsQuality::from_fsr_mode(QualityMode::UltraPerformance),
        XeSsQuality::UltraPerformance
    );
}
