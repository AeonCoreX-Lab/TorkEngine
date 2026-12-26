//! Link setup for the optional Assimp backend.
//!
//! Only active with `--features assimp`. The Assimp library itself is
//! never vendored into this repo: build/install Assimp v6.0.6 (BSD-3)
//! and set `ASSIMP_LIB_DIR` to the directory holding `libassimp`.
//! Set `ASSIMP_STATIC=1` when linking a static `libassimp.a`
//! (then zlib is linked too, which Assimp depends on).

fn main() {
    println!("cargo:rerun-if-env-changed=ASSIMP_LIB_DIR");
    println!("cargo:rerun-if-env-changed=ASSIMP_STATIC");
    if std::env::var_os("CARGO_FEATURE_ASSIMP").is_none() {
        return;
    }
    if let Ok(dir) = std::env::var("ASSIMP_LIB_DIR") {
        println!("cargo:rustc-link-search=native={dir}");
    }
    if std::env::var("ASSIMP_STATIC").is_ok_and(|v| v == "1") {
        println!("cargo:rustc-link-lib=static=assimp");
        println!("cargo:rustc-link-lib=z");
    } else {
        println!("cargo:rustc-link-lib=assimp");
    }
    // Assimp is C++; the C API still needs the C++ runtime at link time.
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("macos") | Ok("ios") => println!("cargo:rustc-link-lib=c++"),
        Ok("windows") => {}
        _ => println!("cargo:rustc-link-lib=stdc++"),
    }
}
