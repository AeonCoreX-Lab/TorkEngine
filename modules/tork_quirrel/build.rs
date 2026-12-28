//! Build script: only does anything when the `quirrel-ffi` feature
//! is enabled. Default builds link nothing native.
//!
//! With the feature on, the upstream SDK built from the pinned
//! source (GaijinEntertainment/quirrel commit 8d091e3858e4cdfc33a5d52a6a12c417f683954f, MIT) must be supplied through the environment:
//!   TORK_QUIRREL_LIB_DIR     directory with the static libraries
//!   TORK_QUIRREL_INCLUDE_DIR directory with the public headers
//! (see the crate README / .github/workflows/native-*.yml for the
//! exact source build). Failing loudly here beats a cryptic
//! linker error, and it makes it impossible to silently link
//! whatever happens to be installed on the system. Our own
//! bridge (native/tork_quirrel_bridge.cpp) is compiled with the system C++ compiler;
//! no build-dependency crates are used.

use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=TORK_QUIRREL_LIB_DIR");
    println!("cargo:rerun-if-env-changed=TORK_QUIRREL_INCLUDE_DIR");
    if env::var_os("CARGO_FEATURE_QUIRREL_FFI").is_none() {
        return;
    }
    let lib_dir = env::var("TORK_QUIRREL_LIB_DIR").unwrap_or_else(|_| {
        panic!(
            "feature `quirrel-ffi` requires TORK_QUIRREL_LIB_DIR pointing at the \
             static libraries built from the pinned upstream source \
             (GaijinEntertainment/quirrel commit 8d091e3858e4cdfc33a5d52a6a12c417f683954f, MIT). See the crate README."
        )
    });
    let include_dir = env::var("TORK_QUIRREL_INCLUDE_DIR").unwrap_or_else(|_| {
        panic!(
            "feature `quirrel-ffi` requires TORK_QUIRREL_INCLUDE_DIR pointing at \
             the pinned upstream public headers (GaijinEntertainment/quirrel commit 8d091e3858e4cdfc33a5d52a6a12c417f683954f, MIT). \
             See the crate README."
        )
    });
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let bridge = manifest.join("native/tork_quirrel_bridge.cpp");
    println!("cargo:rerun-if-changed={}", bridge.display());
    println!("cargo:rerun-if-changed={}", manifest.join("native").display());

    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let obj = out.join("tork_bridge.o");
    let archive = out.join("libtork_bridge.a");
    let cxx = env::var("CXX").unwrap_or_else(|_| "c++".to_string());
    let mut cmd = Command::new(&cxx);
    cmd.args(["-std=c++17", "-O2", "-fPIC", "-Wall", "-Wextra", "-c"]);
    cmd.arg(format!("-I{}", PathBuf::from(&include_dir).join("include").display()));
    cmd.arg(format!("-I{}", PathBuf::from(&include_dir).join("sqmodules").display()));
    cmd.arg(format!("-I{}", PathBuf::from(&include_dir).join("sqrat/include").display()));
    cmd.arg(format!("-I{include_dir}"));
    cmd.arg(format!("-I{}", manifest.join("native").display()));
    cmd.arg(&bridge).arg("-o").arg(&obj);
    let status = cmd.status().expect("run C++ compiler (set CXX)");
    assert!(status.success(), "compiling {} failed", bridge.display());
    let _ = std::fs::remove_file(&archive);
    let status = Command::new("ar")
        .args(["rcs"])
        .arg(&archive)
        .arg(&obj)
        .status()
        .expect("run ar");
    assert!(status.success(), "archiving libtork_bridge.a failed");

    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-search=native={lib_dir}");
    println!("cargo:rustc-link-lib=static=tork_bridge");
    println!("cargo:rustc-link-lib=static=sqmodules");
    println!("cargo:rustc-link-lib=static=sqstdlib");
    // libsquirrel and libquirrel-compiler reference each other
    // circularly; whole-archive both so single-pass linkers
    // (arm64 ld) resolve both directions (cargo deduplicates a
    // repeated -l, so repeating the lib does not help).
    println!("cargo:rustc-link-lib=static:+whole-archive=squirrel");
    println!("cargo:rustc-link-lib=static:+whole-archive=quirrel-compiler");
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    match target_os.as_str() {
        "macos" | "ios" => println!("cargo:rustc-link-lib=c++"),
        "windows" => {}
        _ => {
            println!("cargo:rustc-link-lib=stdc++");
            println!("cargo:rustc-link-lib=pthread");
            println!("cargo:rustc-link-lib=dl");
            println!("cargo:rustc-link-lib=m");
        }
    }
}
