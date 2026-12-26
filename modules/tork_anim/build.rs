//! Build script: only does anything when the `ozz` feature is
//! enabled. Default builds compile/link nothing native.
//!
//! With the feature on, `TORK_OZZ_DIR` must point at an
//! ozz-animation install built from the pinned source
//! (0.17.0, commit 744eb9d99f606eda849acb0b1204f7a3dc20bca1,
//! FBX off — see README) with `include/` and `lib/` subdirs.
//! The script compiles our C-ABI shim (shim/tork_ozz_shim.cc)
//! with $CXX (default `c++`) and links the ozz runtime libs
//! found in $TORK_OZZ_DIR/lib plus the C++ standard library.
//! No `cc` crate dependency: one translation unit, plain flags.

use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=TORK_OZZ_DIR");
    println!("cargo:rerun-if-env-changed=CXX");
    println!("cargo:rerun-if-changed=shim/tork_ozz_shim.cc");
    println!("cargo:rerun-if-changed=include/tork_ozz_shim.h");
    if env::var_os("CARGO_FEATURE_OZZ").is_none() {
        return;
    }
    let dir = env::var("TORK_OZZ_DIR").unwrap_or_else(|_| {
        panic!(
            "feature `ozz` requires TORK_OZZ_DIR to point at an ozz-animation \
             0.17.0 install (include/ + lib/) built from source with FBX off. \
             See modules/tork_anim/README.md."
        )
    });
    let root = PathBuf::from(&dir);
    let include = root.join("include");
    let lib = root.join("lib");
    assert!(
        include.join("ozz/animation/runtime/sampling_job.h").exists(),
        "TORK_OZZ_DIR={dir} does not look like an ozz install: \
         include/ozz/animation/runtime/sampling_job.h missing"
    );

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let obj = out_dir.join("tork_ozz_shim.o");
    let archive = out_dir.join("libtork_ozz_shim.a");
    let cxx = env::var("CXX").unwrap_or_else(|_| "c++".to_string());
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));

    let status = Command::new(&cxx)
        .args(["-std=c++17", "-O2", "-fPIC", "-c"])
        .arg(manifest.join("shim/tork_ozz_shim.cc"))
        .arg("-I")
        .arg(manifest.join("include"))
        .arg("-I")
        .arg(&include)
        .arg("-o")
        .arg(&obj)
        .status()
        .unwrap_or_else(|e| panic!("failed to run {cxx}: {e}"));
    assert!(status.success(), "compiling tork_ozz_shim.cc failed");

    let status = Command::new("ar")
        .arg("rcs")
        .arg(&archive)
        .arg(&obj)
        .status()
        .expect("failed to run ar");
    assert!(status.success(), "archiving tork_ozz_shim failed");

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=tork_ozz_shim");
    println!("cargo:rustc-link-search=native={}", lib.display());
    // Link whichever runtime archives the install provides:
    // upstream CMake splits ozz_animation/ozz_geometry/ozz_base;
    // a merged archive is also accepted.
    let mut linked = false;
    for name in ["ozz_animation", "ozz_geometry", "ozz_base"] {
        let candidates = [
            lib.join(format!("lib{name}.a")),
            lib.join(format!("{name}.lib")),
            lib.join(format!("lib{name}.so")),
            lib.join(format!("lib{name}.dylib")),
        ];
        if candidates.iter().any(|p| p.exists()) {
            println!("cargo:rustc-link-lib={name}");
            linked = true;
        }
    }
    assert!(
        linked,
        "no ozz runtime libraries found in {} (expected libozz_animation.a etc.)",
        lib.display()
    );
    // C++ standard library for the shim + ozz runtime.
    if cfg!(target_os = "macos") {
        println!("cargo:rustc-link-lib=c++");
    } else if !cfg!(target_os = "windows") {
        println!("cargo:rustc-link-lib=stdc++");
    }
}
