//! Links FluidSynth only when the `fluidsynth-ffi` feature is on.
//!
//! FluidSynth is LGPL-2.1-or-later: the link is deliberately
//! DYNAMIC (`dylib`), never static, and the feature is never a
//! default. Set `TORK_FLUIDSYNTH_LIB_DIR` to a directory holding
//! `libfluidsynth.so` / `fluidsynth.lib` if it is not on the
//! system library path. Shipping a build with this feature on
//! must include the LGPL licence text and a way for the end user
//! to replace the FluidSynth shared library (relinking).
use std::env;

fn main() {
    println!("cargo:rerun-if-env-changed=TORK_FLUIDSYNTH_LIB_DIR");
    if env::var_os("CARGO_FEATURE_FLUIDSYNTH_FFI").is_none() {
        return;
    }
    if let Ok(dir) = env::var("TORK_FLUIDSYNTH_LIB_DIR") {
        println!("cargo:rustc-link-search=native={dir}");
    }
    println!("cargo:rustc-link-lib=dylib=fluidsynth");
}
