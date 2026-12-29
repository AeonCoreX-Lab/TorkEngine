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

fn faust_codegen() {
    // Regenerate leaves/water Rust from dsp/*.dsp into OUT_DIR.
    // Fails loudly if the compiler is missing or if generated
    // metadata declares a GPL library function (which would
    // make the generated file copyleft).
    let manifest = env::var("CARGO_MANIFEST_DIR").unwrap();
    let out_dir = env::var("OUT_DIR").unwrap();
    let faust = env::var("FAUST").unwrap_or_else(|_| "faust".to_string());
    for (dsp, class, out) in [
        ("dsp/leaves.dsp", "LeavesDsp", "leaves.rs"),
        ("dsp/water.dsp", "WaterDsp", "water.rs"),
    ] {
        println!("cargo:rerun-if-changed={manifest}/{dsp}");
        let out_path = format!("{out_dir}/{out}");
        let status = std::process::Command::new(&faust)
            .args([
                "-lang",
                "rust",
                "-cn",
                class,
                "-o",
                &out_path,
                &format!("{manifest}/{dsp}"),
            ])
            .status()
            .unwrap_or_else(|e| {
                panic!("feature `faust-codegen` requires the Faust compiler ({faust}): {e}")
            });
        assert!(status.success(), "faust failed on {dsp}");
        let generated = std::fs::read_to_string(&out_path).unwrap();
        assert!(
            !generated.contains("license\", r\"GPL") && !generated.contains("licence\", r\"GPL"),
            "{dsp} imports a GPL-declared Faust library function; generated code would be copyleft"
        );
    }
}

fn main() {
    println!("cargo:rerun-if-env-changed=FAUST");
    if env::var_os("CARGO_FEATURE_FAUST_CODEGEN").is_some() {
        faust_codegen();
    }
    println!("cargo:rerun-if-env-changed=TORK_LIBPD_LIB_DIR");
    println!("cargo:rerun-if-env-changed=TORK_SOLOUD_LIB_DIR");
    let pd = env::var_os("CARGO_FEATURE_LIBPD_FFI").is_some();
    let soloud = env::var_os("CARGO_FEATURE_SOLOUD_FFI").is_some();
    if !pd && !soloud {
        return;
    }
    if pd {
        link(
            "TORK_LIBPD_LIB_DIR",
            "pd",
            "libpd/libpd 0.16.1 (BSD-3-Clause)",
        );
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
