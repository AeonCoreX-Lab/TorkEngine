//! Build script: only does anything with the `manifold-ffi`
//! feature. The Manifold SDK built from the pinned source
//! (elalish/manifold v4.0.0, Apache-2.0) must be supplied via
//! TORK_MANIFOLD_LIB_DIR (directory with libmanifoldc.a and
//! libmanifold.a). Failing loudly beats silently linking a
//! system copy. See README / native-manifold workflow.
use std::env;

fn main() {
    println!("cargo:rerun-if-env-changed=TORK_MANIFOLD_LIB_DIR");
    if env::var_os("CARGO_FEATURE_MANIFOLD_FFI").is_none() {
        return;
    }
    let lib_dir = env::var("TORK_MANIFOLD_LIB_DIR").unwrap_or_else(|_| {
        panic!(
            "feature `manifold-ffi` requires TORK_MANIFOLD_LIB_DIR pointing at \
             libmanifoldc.a/libmanifold.a built from elalish/manifold v4.0.0 \
             (Apache-2.0). See the crate README."
        )
    });
    println!("cargo:rustc-link-search=native={lib_dir}");
    println!("cargo:rustc-link-lib=static=manifoldc");
    println!("cargo:rustc-link-lib=static=manifold");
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
