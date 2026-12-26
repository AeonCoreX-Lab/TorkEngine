//! Build script: only does anything when the `fsr-sdk` feature
//! is enabled. Default builds link nothing native.
//!
//! With the feature on, the FSR 3.1 upscaler component library
//! built from the pinned FidelityFX SDK source (v1.1.4, MIT)
//! must be in `$TORK_FSR_SDK_LIB_DIR` as
//! `libffx_fsr3upscaler.a` (see README /
//! `.github/workflows/native-fsr.yml` for the exact source
//! build). Failing loudly here beats a cryptic linker error,
//! and it makes it impossible to silently link a prebuilt AMD
//! DLL — TorkEngine builds the upscaler from source only.

use std::env;

fn main() {
    println!("cargo:rerun-if-env-changed=TORK_FSR_SDK_LIB_DIR");
    if env::var_os("CARGO_FEATURE_FSR_SDK").is_none() {
        return;
    }
    match env::var("TORK_FSR_SDK_LIB_DIR") {
        Ok(dir) if !dir.trim().is_empty() => {
            println!("cargo:rustc-link-search=native={dir}");
            println!("cargo:rustc-link-lib=static=ffx_fsr3upscaler");
            let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
            match target_os.as_str() {
                "macos" | "ios" => println!("cargo:rustc-link-lib=c++"),
                "windows" => {}
                _ => println!("cargo:rustc-link-lib=stdc++"),
            }
        }
        _ => panic!(
            "feature `fsr-sdk` requires TORK_FSR_SDK_LIB_DIR pointing at \
             libffx_fsr3upscaler.a built from the pinned FidelityFX SDK \
             v1.1.4 source (MIT). See modules/tork_upscale/README.md."
        ),
    }
}
