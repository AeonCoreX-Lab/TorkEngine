//! Compile upstream C++ sources + our bridge into a static
//! library with the system C++ compiler. No `cc`/`cmake`
//! build-dependency: the engines we build from source here
//! (Bullet core, ReactPhysics3D, Newton) are plain source
//! trees, and keeping the build script dependency-free means
//! the default (Jolt + Rapier) build compiles nothing extra.
//!
//! Incremental: an archive whose stamp (pin tag + bridge
//! content hash + source list hash) is unchanged is reused, so
//! toggling features does not rebuild a whole engine.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

pub fn collect_cpp(root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    let mut paths: Vec<PathBuf> =
        entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect_cpp(&path, out);
        } else if path.extension().is_some_and(|e| e == "cpp") {
            out.push(path);
        }
    }
}

fn fnv1a(bytes: &[u8], mut hash: u64) -> u64 {
    for b in bytes {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    hash
}

fn stamp_for(tag: &str, bridge: &Path, sources: &[PathBuf]) -> String {
    let mut hash = fnv1a(tag.as_bytes(), 0xcbf2_9ce4_8422_2325);
    if let Ok(content) = std::fs::read(bridge) {
        hash = fnv1a(&content, hash);
    }
    for src in sources {
        hash = fnv1a(src.to_string_lossy().as_bytes(), hash);
    }
    format!("{tag}:{hash:016x}:{}", sources.len())
}

fn jobs() -> usize {
    std::env::var("TORK_PHYSICS_BUILD_JOBS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2)
        .clamp(1, 8)
}

/// Build `libtork_<name>_upstream.a` in OUT_DIR and emit the
/// cargo link directives. `sources` are upstream .cpp files;
/// `bridge` is our own native/<name>_bridge.cpp.
pub fn build_static_lib(
    name: &str,
    tag: &str,
    bridge: &Path,
    include_dirs: &[PathBuf],
    defines: &[&str],
    extra_flags: &[&str],
    sources: &[PathBuf],
) {
    let out = crate::fetch::out_dir();
    let lib_name = format!("tork_{name}_upstream");
    let archive = out.join(format!("lib{lib_name}.a"));
    let stamp_path = out.join(format!("{lib_name}.stamp"));
    let stamp = stamp_for(tag, bridge, sources);

    println!("cargo:rerun-if-changed={}", bridge.display());
    println!("cargo:rerun-if-env-changed=TORK_PHYSICS_BUILD_JOBS");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static={lib_name}");
    link_cxx_stdlib();

    if archive.is_file()
        && std::fs::read_to_string(&stamp_path)
            .is_ok_and(|s| s.trim() == stamp)
    {
        return;
    }

    let obj_dir = out.join(format!("{lib_name}-objs"));
    let _ = std::fs::remove_dir_all(&obj_dir);
    std::fs::create_dir_all(&obj_dir).expect("create object dir");

    let cxx = std::env::var("CXX").unwrap_or_else(|_| "c++".to_string());
    let mut all: Vec<(PathBuf, bool)> =
        sources.iter().map(|s| (s.clone(), false)).collect();
    all.push((bridge.to_path_buf(), true));

    let next = AtomicUsize::new(0);
    let failures = AtomicUsize::new(0);
    let workers = jobs().min(all.len().max(1));
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= all.len() {
                    break;
                }
                let (src, is_bridge) = &all[i];
                let obj = obj_dir.join(format!("{i}.o"));
                let mut cmd = Command::new(&cxx);
                cmd.args(["-std=c++17", "-O2", "-fPIC", "-c"]);
                if *is_bridge {
                    cmd.args(["-Wall", "-Wextra"]);
                } else {
                    // Upstream code: silence its warnings, they
                    // are not ours to fix in a build log.
                    cmd.arg("-w");
                }
                for define in defines {
                    cmd.arg(format!("-D{define}"));
                }
                cmd.args(extra_flags);
                for dir in include_dirs {
                    cmd.arg(format!("-I{}", dir.display()));
                }
                cmd.arg(src).arg("-o").arg(&obj);
                match cmd.status() {
                    Ok(status) if status.success() => {}
                    other => {
                        eprintln!(
                            "tork_physics: compiling {} failed: {other:?}",
                            src.display()
                        );
                        failures.fetch_add(1, Ordering::Relaxed);
                    }
                }
            });
        }
    });
    assert!(
        failures.load(Ordering::Relaxed) == 0,
        "compiling upstream {name} ({tag}) failed; see errors above. \
         A C++17 compiler is required (set CXX)."
    );

    let _ = std::fs::remove_file(&archive);
    let mut ar = Command::new("ar");
    ar.arg("rcs").arg(&archive);
    for i in 0..all.len() {
        ar.arg(obj_dir.join(format!("{i}.o")));
    }
    let status = ar.status().expect("run ar");
    assert!(status.success(), "archiving lib{lib_name}.a failed");
    std::fs::write(&stamp_path, stamp).expect("write build stamp");
}

pub fn link_cxx_stdlib() {
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    match target_os.as_str() {
        "macos" | "ios" => println!("cargo:rustc-link-lib=c++"),
        "windows" => {}
        _ => println!("cargo:rustc-link-lib=stdc++"),
    }
}
