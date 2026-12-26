# tork_daslang — daslang scripting host layer (Rust)

Scripting support for TorkEngine built around
[daslang](https://github.com/GaijinEntertainment/daScript)
(formerly daScript), Gaijin Entertainment's statically typed,
high-performance scripting language for games. daslang is
**default-enabled** in the module registry (user decision
2026-12-26) with **GDScript staying on alongside**; the native
SDK tier links when the `daslang-ffi` feature is on, which is a
build decision, not a runtime toggle.

The host layer here is TorkEngine's own Rust implementation, zero
dependencies, MIT (this crate). No daslang source is vendored or
copied; the SDK is built from the pinned upstream source and
linked through our own bridge.

## Licence (verified from the primary source)

- Upstream repository: <https://github.com/GaijinEntertainment/daScript>
- Licence file: <https://github.com/GaijinEntertainment/daScript/blob/v0.6.5/LICENSE>
  — **BSD 3-Clause License** (SPDX: `BSD-3-Clause`), checked
  2026-12-26 at the pinned tag **v0.6.5** (latest stable release;
  copyright Gaijin Games Kft.). The CI workflow re-verifies the
  licence file at this exact tag before building. Vendored
  third-party components keep their own licences (`*.LICENSE`
  files in the SDK bundle); our build disables every optional
  upstream module, so only the core SDK libraries link.
- Attribution: daslang / daScript is a project of Gaijin
  Entertainment. When the SDK is eventually linked and shipped, its
  copyright notice, licence conditions, and disclaimer must be
  reproduced in the distribution (BSD-3-Clause clauses 1–2), and
  neither Gaijin's name nor its contributors' names may be used to
  endorse TorkEngine (clause 3). No endorsement is claimed here.

## What is implemented (host layer)

Modular `src/`, one concern per file:

| File | Role |
| --- | --- |
| `manifest.rs` | Strict script-module manifest (`name`, `version`, `entry`, `mode`, `sources`, `imports`); unknown/duplicate keys, path traversal, non-`.das` sources are errors |
| `types.rs` | Script types + `fn name(params) -> ret` signature parsing and argument checking (only implicit widening: `int -> float`) |
| `binding.rs` | Binding registry: host function/type registration, duplicate and unknown-type rejection, manifest import verification against exact signatures |
| `watcher.rs` | Hot-reload watcher: FNV-1a content hash + mtime/length stamps; mtime-only touches do not reload; `poll_fs` reports added/modified/removed |
| `queue.rs` | Bounded compile-request queue: per-module coalescing (newest hash, highest priority), priority + FIFO order, cancel |
| `sandbox.rs` | Sandbox limits (fuel, wall time, memory bytes, call depth) and a `Budget` accountant enforcing all four; zero is invalid, not unlimited |
| `diagnostic.rs` | Maps raw compiler lines (`file.das:12:5: error: ...`) to TorkEngine diagnostics with stable codes (`TDAS001` parse, `TDAS002` type, `TDAS003` binding, `TDAS004` sandbox, `TDAS005` runtime) |
| `mode.rs` | `ExecutionMode` (`Interpreter` / `Aot` / `Jit` / `Hybrid`) and constraint-based selection; a requested mode that violates platform constraints (e.g. non-AOT on an AOT-required platform, JIT without LLVM) is an error, never a silent downgrade |
| `host.rs` | `ScriptHost` facade: validates manifest + bindings before queueing, watcher changes re-queue (coalesced), queue draining records explicit per-module state |
| `ffi.rs` | Native SDK boundary (see below) |
| `error.rs` | Typed errors, including `FeatureDisabled` and `NotImplemented` |

Scripts get no ambient access: a host function or type exists for
them only if registered in the `BindingRegistry`, and a manifest
whose declared imports do not match the registry exactly is refused
before any compile is queued.

## Native bridge and the `daslang-ffi` feature

`native/tork_daslang.h` declares the C ABI and
`native/tork_daslang_bridge.cpp` implements it against the real
daslang C++ embedding API (`include/daScript/daScript.h`):
process-global module initialization (`NEED_ALL_DEFAULT_MODULES`
+ `Module::Initialize`, once), compile with mode + sandbox
limits + diagnostic callback, simulate, and call exported
functions by name (with int result). Host functions registered
through the bridge are bound into a process-global `tork_host`
daslang module as `def name() : int` (scripts write
`require tork_host`); daslang's `addExtern` binds compile-time
function pointers, so dynamic registration goes through 64 slot
trampolines and exhaustion is an explicit error. The Rust
`NativeHost` in `src/ffi.rs` wraps the bridge;
`compile_module` creates a host, compiles + simulates, drops it.

There is **no build-script stub and no silent fallback**:

- Feature off: SDK entry points return `Error::FeatureDisabled`.
- Feature on (`--features daslang-ffi`): `build.rs` compiles the
  bridge and links `libDaScript.a`, `libDaScript_runtime.a` and
  `libUriParser.a` from `$TORK_DASLANG_LIB_DIR`, headers from
  `$TORK_DASLANG_INCLUDE_DIR` (pinned source checkout root).
  Missing env vars fail the build loudly with instructions.
- Interpreter mode is the linked pipeline. AOT/JIT/Hybrid
  compile requests fail explicitly in the bridge
  (`only interpreter mode is linked`), never silently downgrade.

Build the SDK from the pinned source (all optional modules off):

```sh
git clone --branch v0.6.5 --depth 1 https://github.com/GaijinEntertainment/daScript
cmake -S daScript -B daslang-build -DCMAKE_BUILD_TYPE=Release \
  -DDAS_CUDA_DISABLED=ON -DDAS_HV_DISABLED=ON -DDAS_GLFW_DISABLED=ON \
  -DDAS_IMGUI_DISABLED=ON -DDAS_VULKAN_DISABLED=ON -DDAS_AUDIO_DISABLED=ON \
  -DDAS_STDDLG_DISABLED=ON -DDAS_MESHOPTIMIZER_DISABLED=ON \
  -DDAS_STBIMAGE_DISABLED=ON -DDAS_METAL_DISABLED=ON \
  -DDAS_ACCELERATE_DISABLED=ON -DDAS_CLIPBOARD_DISABLED=ON \
  -DDAS_PUGIXML_DISABLED=ON -DDAS_TOOLS_DISABLED=ON \
  -DDAS_TREE_SITTER_DISABLED=ON -DDAS_TERMINAL_DISABLED=ON \
  -DDAS_AOT_EXAMPLES_DISABLED=ON -DDAS_TUTORIAL_DISABLED=ON \
  -DDAS_TESTS_DISABLED=ON -DDAS_MODULES_INCLUDE=
cmake --build daslang-build --target libDaScript
export TORK_DASLANG_LIB_DIR=$PWD/daScript/lib
export TORK_DASLANG_INCLUDE_DIR=$PWD/daScript
export DAS_ROOT=$PWD/daScript
cargo test --features daslang-ffi
```

CI proof: `.github/workflows/native-daslang.yml` (manual
dispatch, pinned `ubuntu-24.04`) builds the SDK from the pinned
tag, verifies the licence file, then runs the host-layer suite
plus `tests/native_sdk.rs`, which registers a host function,
compiles a real `.das` module that calls it (42), runs a loop
function (10), and checks AOT is an explicit error.

## Honest limits

- AOT-to-C++ generation and LLVM JIT are mode selections only;
  the bridge links the interpreter pipeline.
- Fuel/memory/call-depth are host-side budgets; `call_int`
  enforces the wall-clock budget after the call returns.
  daslang has no pre-emptive fuel hook in its public API, so
  this is stated, not hidden.
- Host-function binding shape is `def name() : int` (the
  declared trampoline); richer signatures are validated by the
  binding registry and bound through compile-time daslang
  modules in game code.
- Registry/editor integration is handled outside this crate.

## Tests

```sh
export PATH=$HOME/.cargo/bin:$PATH
cargo test                          # host layer, feature off
cargo test --features daslang-ffi   # + native SDK smoke (needs env above)
```
