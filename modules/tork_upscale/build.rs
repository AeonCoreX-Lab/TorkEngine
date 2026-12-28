//! Build script: only does anything when the `fsr-sdk` feature
//! is enabled. Default builds link nothing native.
//!
//! With the feature on, the FSR 3.1 upscaler component library
//! built from the pinned FidelityFX SDK source (v1.1.4, MIT)
//! must be in `$TORK_FSR_SDK_LIB_DIR` as
//! `libffx_fsr3upscaler.a` (see README /
//! `.github/workflows/native-fsr.yml` for the exact source
//! build). When the Vulkan backend library
//! `libffx_backend_vk.a` is in the same directory it is linked
//! too, plus the system Vulkan loader it calls. Failing loudly
//! here beats a cryptic linker error, and it makes it
//! impossible to silently link a prebuilt AMD DLL — TorkEngine
//! builds the upscaler from source only.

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
            // Vulkan backend (ffxGetInterfaceVK & friends), built
            // from the same pinned source with shader blobs from
            // native/gen_fsr_blobs.py. Optional so a component-only
            // build still links; CI always builds both.
            if std::path::Path::new(&dir).join("libffx_backend_vk.a").exists() {
                println!("cargo:rustc-link-lib=static=ffx_backend_vk");
                println!("cargo:rustc-link-lib=vulkan");
            }
            let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
            match target_os.as_str() {
                "macos" | "ios" => println!("cargo:rustc-link-lib=c++"),
                // Android NDK: the SDK objects are clang++/libc++
                // built. Shared libc++: static libc++ duplicates
                // rust_eh_personality against Rust std (proven in
                // native-fsr android-arm64 CI), so
                // libc++_shared.so ships beside the GDExtension.
                "android" => println!("cargo:rustc-link-lib=c++_shared"),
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
