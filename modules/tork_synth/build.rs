//! Build script: links libpd and/or SoLoud only when their
//! features are on. SDKs built from pinned sources must be
//! supplied via TORK_LIBPD_LIB_DIR / TORK_SOLOUD_LIB_DIR.
//! Pins: libpd/libpd 0.16.1 (BSD-3-Clause),
//! jarikomppa/soloud e82fd32c1f62183922f08c14c814a02b58db1873
//! (zlib/libpng). See README / native-synth workflow.
use std::env;

fn link(env_var: &str, lib: &str, pin: &str) {
    let dir = env::var(env_var).unwrap_or_else(|_| {
        panic!("feature requires {env_var} pointing at lib{lib}.a built from {pin}. See README.")
    });
    println!("cargo:rustc-link-search=native={dir}");
    println!("cargo:rustc-link-lib=static={lib}");
}

fn main() {
    println!("cargo:rerun-if-env-changed=TORK_LIBPD_LIB_DIR");
    println!("cargo:rerun-if-env-changed=TORK_SOLOUD_LIB_DIR");
    let pd = env::var_os("CARGO_FEATURE_LIBPD_FFI").is_some();
    let soloud = env::var_os("CARGO_FEATURE_SOLOUD_FFI").is_some();
    if !pd && !soloud {
        return;
    }
    if pd {
        link("TORK_LIBPD_LIB_DIR", "pd", "libpd/libpd 0.16.1 (BSD-3-Clause)");
    }
    if soloud {
        link(
            "TORK_SOLOUD_LIB_DIR",
            "soloud",
            "jarikomppa/soloud e82fd32c (zlib/libpng)",
        );
    }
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
