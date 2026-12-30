//! Build script for the optional upstream physics engines.
//!
//! With no `*-upstream` feature enabled this is a no-op: the
//! default build (Jolt marker + Rapier) fetches and compiles
//! nothing. Each enabled engine resolves its pinned source
//! (see `fetch.rs` / `pins.rs`), compiles the licence-clean
//! core plus our bridge in `native/`, and links it statically.
//!
//! PhysX and MuJoCo are the exceptions: their SDK builds
//! (CMake presets +
//! Packman-downloaded dependencies) is too heavy and too
//! network-dependent to run inside a Cargo build script, and
//! NVIDIA's prebuilt binaries are under Omniverse terms (not
//! the Apache-2.0 source licence). So `physx-upstream`
//! requires `TORK_PHYSX_DIR` pointing at an SDK the user built
//! from the pinned source tag; we compile only our bridge
//! against its headers and link its static libraries.

mod compile;
mod fetch;
mod pins;

use pins::{feature_enabled, Pin, PINS};
use std::path::PathBuf;

fn pin(name: &str) -> &'static Pin {
 PINS.iter().find(|p| p.name == name).unwrap()
}

fn bridge(name: &str) -> PathBuf {
 fetch::manifest_dir()
.join("native")
.join(format!("{name}_bridge.cpp"))
}

fn build_bullet() {
 let pin = pin("bullet");
 let src = fetch::resolve_source(pin);
 // Only the zlib-licensed core: BulletCollision,
 // BulletDynamics, LinearMath. Extras, examples/
 // ThirdPartyLibs, Bullet3* (OpenCL) and clew are excluded
 // by licence and by need.
 let mut sources = Vec::new();
 for dir in ["BulletCollision", "BulletDynamics", "LinearMath"] {
 compile::collect_cpp(&src.join("src").join(dir), &mut sources);
 }
 assert!(!sources.is_empty(), "no Bullet sources under {}", src.display());
 compile::build_static_lib("bullet",
 pin.tag,
 &bridge("bullet"),
 &[src.join("src"), fetch::manifest_dir().join("native")],
 &[],
 &[],
 &sources,);
}

fn build_reactphysics3d() {
 let pin = pin("reactphysics3d");
 let src = fetch::resolve_source(pin);
 let mut sources = Vec::new();
 compile::collect_cpp(&src.join("src"), &mut sources);
 assert!(!sources.is_empty(),
 "no ReactPhysics3D sources under {}",
 src.display());
 compile::build_static_lib("reactphysics3d",
 pin.tag,
 &bridge("reactphysics3d"),
 &[src.join("include"), fetch::manifest_dir().join("native")],
 &[],
 &[],
 &sources,);
}

fn build_newton() {
 let pin = pin("newton");
 let src = fetch::resolve_source(pin);
 // Newton 4.02 layout is resolved in build_newton_sources;
 // see docs/upstream-backends.md for the verified tree.
 let (include_dirs, sources, defines, flags) = newton_layout(&src);
 assert!(!sources.is_empty(),
 "no Newton sources under {} (tag {})",
 src.display(),
 pin.tag);
 let mut includes = include_dirs;
 includes.push(fetch::manifest_dir().join("native"));
 compile::build_static_lib("newton",
 pin.tag,
 &bridge("newton"),
 &includes,
 &defines,
 &flags,
 &sources,);
 // Newton uses std::thread internally.
 let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
 if target_os == "linux" {
 println!("cargo:rustc-link-lib=pthread");
 }
}

/// Newton v4.02 tree (verified): the SDK lives in
/// `newton-4.00/sdk/`; its CMakeLists compiles dTinyxml, dCore,
/// dCollision, dNewton (+ dModels/dJoints/dIkSolver/dParticles/
/// dVehicle/dCharacter) as one static library with
/// `_D_SINGLE_LIBRARY` and `-fms-extensions` on GCC/Clang. We
/// mirror exactly that source set -- applications/, thirdParty/,
/// dProfiler and the AVX2/CUDA/OpenCL solver extensions are
/// excluded (no AVX2 define, so the portable solver is used).
fn newton_layout(src: &std::path::Path,) -> (Vec<PathBuf>,
 Vec<PathBuf>,
 Vec<&'static str>,
 Vec<&'static str>,) {
 let sdk = src.join("newton-4.00/sdk");
 let dirs = [
 "dTinyxml",
 "dCore",
 "dCollision",
 "dNewton",
 "dNewton/dModels",
 "dNewton/dJoints",
 "dNewton/dIkSolver",
 "dNewton/dParticles",
 "dNewton/dModels/dVehicle",
 "dNewton/dModels/dCharacter",
 ];
 let include_dirs: Vec<PathBuf> =
 dirs.iter().map(|d| sdk.join(d)).collect();
 // Top-level.cpp per directory only (upstream CMake globs
 // non-recursively); recursive collection would pull in the
 // dExtensions solver variants.
 let mut sources = Vec::new();
 for dir in &include_dirs {
 if let Ok(entries) = std::fs::read_dir(dir) {
 let mut paths: Vec<PathBuf> = entries
.flatten()
.map(|e| e.path())
.filter(|p| {
 p.extension().is_some_and(|e| e == "cpp")
 })
.collect();
 paths.sort();
 sources.extend(paths);
 }
 }
 (include_dirs,
 sources,
 vec!["_D_SINGLE_LIBRARY"],
 vec!["-fms-extensions"],)
}

fn build_physx() {
 let pin = pin("physx");
 println!("cargo:rerun-if-env-changed={}", pin.env_dir);
 let dir = std::env::var(pin.env_dir).unwrap_or_else(|_| {
 panic!("physx-upstream requires {} pointing at a PhysX SDK built \
 from source at tag {} ({}). Prebuilt NVIDIA binaries are \
 under Omniverse terms and are not used. Build steps: \
 docs/upstream-backends.md",
 pin.env_dir, pin.tag, pin.repo)
 });
 let dir = PathBuf::from(dir);
 // Accept either a source checkout with built libraries under
 // physx/bin/<platform>/checked (or release), or an install
 // tree with include/ + lib/.
 let (include_dir, lib_dir) = if dir.join("physx/include").is_dir() {
 let mut found = None;
 for cfg in ["release", "checked", "profile", "debug"] {
 let bin = dir.join("physx/bin");
 if let Ok(entries) = std::fs::read_dir(&bin) {
 for entry in entries.flatten() {
 let candidate = entry.path().join(cfg);
 // A generated-but-unbuilt config directory is
 // empty; only accept one holding real libraries.
 let has_libs = std::fs::read_dir(&candidate)
.map(|mut it| {
 it.any(|e| {
 e.map(|e| {
 let n = e.file_name().to_string_lossy().to_string();
 n.starts_with("libPhysX") && n.ends_with(".a")
 })
.unwrap_or(false)
 })
 })
.unwrap_or(false);
 if has_libs {
 found = Some(candidate);
 }
 }
 }
 if found.is_some() {
 break;
 }
 }
 (dir.join("physx/include"),
 found.unwrap_or_else(|| {
 panic!("no built PhysX libraries under {}/physx/bin/*/<config>; \
 build the SDK from the pinned source first \
 (docs/upstream-backends.md)",
 dir.display())
 }),)
 } else if dir.join("include").is_dir() && dir.join("lib").is_dir() {
 (dir.join("include"), dir.join("lib"))
 } else {
 panic!("{}={} is neither a PhysX source checkout (physx/include) \
 nor an install tree (include/ + lib/)",
 pin.env_dir,
 dir.display());
 };

 // Link every PhysX static library present, in a stable
 // order, plus our bridge archive.
 println!("cargo:rustc-link-search=native={}", lib_dir.display());
 let mut libs: Vec<String> = Vec::new();
 if let Ok(entries) = std::fs::read_dir(&lib_dir) {
 for entry in entries.flatten() {
 let name = entry.file_name().to_string_lossy().to_string();
 if let Some(stripped) = name
.strip_prefix("lib")
.and_then(|n| n.strip_suffix(".a"))
 {
 if stripped.starts_with("PhysX") {
 libs.push(stripped.to_string());
 }
 }
 }
 }
 libs.sort();
 assert!(!libs.is_empty(),
 "no libPhysX*.a in {}; build the SDK from source first",
 lib_dir.display());
 compile::build_static_lib("physx",
 pin.tag,
 &bridge("physx"),
 &[include_dir, fetch::manifest_dir().join("native")],
 &["NDEBUG"],
 &[],
 &[],);
 for lib in libs {
 println!("cargo:rustc-link-lib=static={lib}");
 }
 // PhysX needs pthread/dl on Linux.
 let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
 if target_os == "linux" {
 println!("cargo:rustc-link-lib=pthread");
 println!("cargo:rustc-link-lib=dl");
 }
}

/// MuJoCo (tag 4.2.0, Apache-2.0): like PhysX, its CMake
/// build fetches dependencies (ccd, tinyxml2, ...) via
/// FetchContent, too network-heavy for a Cargo build script.
/// `mujoco-upstream` therefore requires `TORK_MUJOCO_DIR`
/// pointing at an install tree built from the pinned source
/// (`cmake -DCMAKE_INSTALL_PREFIX=...` then `cmake --install`):
/// `include/mujoco/mujoco.h` plus `lib/libmujoco.*`. Only our
/// bridge is compiled here; it links that library. Build
/// steps: docs/upstream-backends.md; CI proof:
/// .github/workflows/native-mujoco.yml.
fn build_mujoco() {
 let pin = pin("mujoco");
 println!("cargo:rerun-if-env-changed={}", pin.env_dir);
 let dir = std::env::var(pin.env_dir).unwrap_or_else(|_| {
 panic!("mujoco-upstream requires {} pointing at a MuJoCo \
 install tree built from source at tag {} ({}). Build steps: \
 docs/upstream-backends.md",
 pin.env_dir, pin.tag, pin.repo)
 });
 let dir = PathBuf::from(dir);
 let include_dir = dir.join("include");
 assert!(
 dir.join(pin.marker).is_file(),
 "{}={} does not look like a MuJoCo install tree (missing {}); \
 expected tag {} built from {}",
 pin.env_dir,
 dir.display(),
 pin.marker,
 pin.tag,
 pin.repo
 );
 // lib/ on Linux/macOS installs, lib64/ on some distros,
 // bin/ + lib/ split on Windows.
 let lib_dir = ["lib", "lib64"]
 .iter()
 .map(|d| dir.join(d))
 .find(|d| {
 std::fs::read_dir(d).is_ok_and(|mut it| {
 it.any(|e| {
 e.is_ok_and(|e| {
 let n = e.file_name().to_string_lossy().to_string();
 n.starts_with("libmujoco.") || n == "mujoco.lib"
 })
 })
 })
 })
 .unwrap_or_else(|| {
 panic!("no libmujoco.* under {}/lib; build and install \
 MuJoCo {} from source first (docs/upstream-backends.md)",
 dir.display(), pin.tag)
 });
 println!("cargo:rustc-link-search=native={}", lib_dir.display());
 compile::build_static_lib("mujoco",
 pin.tag,
 &bridge("mujoco"),
 &[include_dir, fetch::manifest_dir().join("native")],
 &[],
 // MuJoCo 4.x public headers need C++20 (compile.rs
 // defaults to C++17; the later -std flag wins).
 &["-std=c++20"],
 &[],);
 println!("cargo:rustc-link-lib=mujoco");
 // MuJoCo ships as a shared library; make test/example
 // binaries find it without LD_LIBRARY_PATH. Shipping games
 // bundle libmujoco beside the executable instead.
 let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
 if target_os == "linux" || target_os == "macos" {
 println!("cargo:rustc-link-arg=-Wl,-rpath,{}", lib_dir.display());
 println!("cargo:rustc-link-lib=pthread");
 println!("cargo:rustc-link-lib=dl");
 println!("cargo:rustc-link-lib=m");
 }
}

fn main() {
 // Re-run when the bridge headers change; per-engine source
 // resolution adds its own rerun-if-env-changed lines.
 println!("cargo:rerun-if-changed={}",
 fetch::manifest_dir()
.join("native/tork_upstream_capi.h")
.display());

 if feature_enabled("bullet-upstream") {
 build_bullet();
 }
 if feature_enabled("reactphysics3d-upstream") {
 build_reactphysics3d();
 }
 if feature_enabled("newton-upstream") {
 build_newton();
 }
 if feature_enabled("physx-upstream") {
 build_physx();
 }
 if feature_enabled("mujoco-upstream") {
 build_mujoco();
 }
 // avian-upstream is a plain Cargo dependency (avian3d);
 // nothing to do here.
}
