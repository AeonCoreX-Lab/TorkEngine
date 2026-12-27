//! Real native SDK smoke test. Only compiled with the
//! `fsr-sdk` feature, which links the FSR 3.1 upscaler
//! component built from the pinned FidelityFX SDK v1.1.4
//! source (see README / native-fsr workflow). These are the
//! SDK's CPU entry points; temporal dispatch is proven
//! separately on lavapipe by native/fsr_dispatch_test.cpp, and
//! in-engine dispatch still needs RenderingDevice handles
//! (README limits).
#![cfg(feature = "fsr-sdk")]

use tork_upscale::fsr_sdk::{quality_mode_value, sys, FFX_OK};
use tork_upscale::QualityMode;

#[test]
fn native_sdk_cpu_entry_points_agree_with_descriptor_math() {
    // Quality ratios are AMD's published FSR values and must
    // match this crate's own quality-mode math exactly.
    for mode in [
        QualityMode::NativeAa,
        QualityMode::Quality,
        QualityMode::Balanced,
        QualityMode::Performance,
        QualityMode::UltraPerformance,
    ] {
        let ratio =
            unsafe { sys::ffxFsr3UpscalerGetUpscaleRatioFromQualityMode(quality_mode_value(mode)) };
        assert!(
            (ratio - mode.upscale_factor()).abs() < 0.001,
            "{mode:?}: SDK ratio {ratio} vs crate {}",
            mode.upscale_factor()
        );
    }

    // Render resolution: Quality at 1920x1080 renders 1280x720.
    let (mut rw, mut rh) = (0u32, 0u32);
    let rc = unsafe {
        sys::ffxFsr3UpscalerGetRenderResolutionFromQualityMode(
            &mut rw,
            &mut rh,
            1920,
            1080,
            quality_mode_value(QualityMode::Quality),
        )
    };
    assert_eq!(rc, FFX_OK);
    assert_eq!((rw, rh), (1280, 720));
    assert_eq!(QualityMode::Quality.render_size((1920, 1080)), (1280, 720));

    // Jitter phase count + offsets from the SDK itself.
    let phases = unsafe { sys::ffxFsr3UpscalerGetJitterPhaseCount(1280, 1920) };
    assert_eq!(phases, 18);
    let (mut jx, mut jy) = (0.0f32, 0.0f32);
    let rc = unsafe { sys::ffxFsr3UpscalerGetJitterOffset(&mut jx, &mut jy, 0, phases) };
    assert_eq!(rc, FFX_OK);
    assert!((-0.5..0.5).contains(&jx) && (-0.5..0.5).contains(&jy), "jitter ({jx}, {jy})");

    println!("FSR_NATIVE_OK ratio/render/jitter agree with SDK v1.1.4");
}
