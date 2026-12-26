//! Build script: only does anything when the `steam-audio` feature
//! is enabled. Default builds link nothing native.
//!
//! With the feature on, the directory containing the Steam Audio
//! library (`libphonon.so` / `phonon.lib` / `libphonon.dylib`,
//! built from the pinned source with IPP off — see README) must be
//! given in `TORK_STEAM_AUDIO_LIB_DIR`. Failing loudly here beats a
//! cryptic linker error, and it makes it impossible to silently
//! link whatever phonon happens to be on the system.

use std::env;

fn main() {
    println!("cargo:rerun-if-env-changed=TORK_STEAM_AUDIO_LIB_DIR");
    if env::var_os("CARGO_FEATURE_STEAM_AUDIO").is_none() {
        return;
    }
    match env::var("TORK_STEAM_AUDIO_LIB_DIR") {
        Ok(dir) if !dir.trim().is_empty() => {
            println!("cargo:rustc-link-search=native={dir}");
            println!("cargo:rustc-link-lib=phonon");
        }
        _ => panic!(
            "feature `steam-audio` requires TORK_STEAM_AUDIO_LIB_DIR to point at a \
             directory containing libphonon built from Steam Audio v4.8.1 \
             (commit 0da18255cca520771f363ee01f100572b39a308e) with IPP off. \
             See modules/tork_audio_spatial/README.md. \
             For a type-check-only pass, point it at any existing directory and \
             run `cargo check` (no linking happens)."
        ),
    }
}
