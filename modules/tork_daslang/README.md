# tork_daslang — optional daslang scripting host layer (Rust)

Optional **compile-time tier** scripting support for TorkEngine,
built around [daslang](https://github.com/GaijinEntertainment/daScript)
(formerly daScript), Gaijin Entertainment's statically typed,
high-performance scripting language for games. This is **not**
TorkEngine's default scripting path: the module is off unless a
project opts in, and enabling it is a build decision, not a runtime
toggle.

The host layer here is TorkEngine's own Rust implementation, zero
dependencies, MIT (this crate). No daslang source is vendored,
copied, or linked yet.

## Licence (verified from the primary source)

- Upstream repository: <https://github.com/GaijinEntertainment/daScript>
- Licence file: <https://github.com/GaijinEntertainment/daScript/blob/master/LICENSE>
  — **BSD 3-Clause License** (SPDX: `BSD-3-Clause`), checked
  2026-12-26 against `master` at commit
  `947debc7887588686194e8b3f127095cb3aabd3e`. The repository README
  states the same and notes vendored third-party components keep
  their own licences (`*.LICENSE` files in the SDK bundle).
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

`native/tork_daslang.h` declares the C ABI for the future C++
bridge (host create/destroy, function registration by signature,
compile with mode + sandbox limits + diagnostic callback, call by
name). The Rust declarations in `src/ffi.rs` mirror it.

There is **no build-script stub and no silent fallback**:

- Feature off (default): SDK entry points return
  `Error::FeatureDisabled`.
- Feature on (`--features daslang-ffi`): until the real daslang
  C++ SDK build/link lands, they return the typed
  `Error::NotImplemented("daslang SDK compile ...")`.

## Honest limits (queued, not done)

- The daslang SDK is **not built or linked**: no script actually
  compiles or runs through this module yet. Building/linking the
  C++ SDK (CMake `find_package(DAS)` upstream), implementing the
  bridge `.cpp`, and wiring fuel/time/memory enforcement into the
  native runtime are queued work.
- AOT-to-C++ generation and LLVM JIT are mode selections only;
  neither pipeline exists here yet.
- Registry/editor integration (module toggle entry) is handled
  outside this crate and is not part of this change.

## Tests

```sh
export PATH=$HOME/.cargo/bin:$PATH
cargo test                          # host layer, feature off
cargo test --features daslang-ffi   # same suite, typed NotImplemented path
```
