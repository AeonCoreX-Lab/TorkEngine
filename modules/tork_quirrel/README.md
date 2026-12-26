# tork_quirrel — optional Quirrel scripting host layer (Rust)

Optional **compile-time tier** scripting support for TorkEngine,
built around [Quirrel](https://github.com/GaijinEntertainment/quirrel),
Gaijin Entertainment's dynamically typed scripting language for
games: C/Java/C++-like syntax, classes, higher-order functions,
generators, coroutines, tail recursion, exception handling,
automatic (reference-counted) memory management, modules with hot
reload, and static code analysis. This is **not** TorkEngine's
default scripting path: the module is off unless a project opts
in, and enabling it is a build decision, not a runtime toggle.

The host layer here is TorkEngine's own Rust implementation, zero
dependencies, MIT (this crate). No Quirrel source is vendored or
copied; with the `quirrel-ffi` feature the VM is built from the
pinned upstream source and linked through our own bridge.

## Licence (verified from the primary source)

- Upstream repository: <https://github.com/GaijinEntertainment/quirrel>
- **Pin: commit `8d091e3858e4cdfc33a5d52a6a12c417f683954f`**
  (v4.57.4 cumulative update), checked 2026-12-26; GitHub reports
  the licence as MIT. The CI workflow re-verifies the copyright
  lines in `COPYRIGHT` at this exact commit before building.
- There is **no `LICENSE` file** in the repository root; the
  licence text lives in the root **`COPYRIGHT`** file. It is the
  standard MIT permission text (SPDX: `MIT`), under two copyright
  lines: `Copyright (c) 2003-2017 Alberto Demichelis` and
  `Copyright (c) 2016-2024 Gaijin Games KFT`.
- Lineage, per the upstream README: Quirrel is based on the
  Squirrel scripting language (Alberto Demichelis), modified to be
  safer, stricter and faster, and branched off as a separate
  language in 2019. Gaijin has used Squirrel with modifications
  since 2006, transitioning to Quirrel since 2019.
- Attribution: Quirrel is a project of Gaijin Entertainment,
  derived from Squirrel by Alberto Demichelis. When the VM is
  eventually linked and shipped, the copyright notice and MIT
  permission notice from `COPYRIGHT` must be included in all
  copies or substantial portions of the software. No endorsement
  by Gaijin Entertainment or Alberto Demichelis is claimed here.

## What is implemented (host layer)

Modular `src/`, one concern per file:

| File | Role |
| --- | --- |
| `manifest.rs` | Strict script-module manifest for `.nut` sources (`name`, `version`, `entry`, `sources`, `capabilities`, `stack_slots`, `gc_threshold`, `classes`, `imports`); unknown/duplicate keys, path traversal, non-`.nut` sources are errors; an explicit capability list is a contract (generator imports / host classes need the matching capability) |
| `value.rs` | Quirrel's dynamic value tags (`null`, `bool`, `integer`, `float`, `string`, `table`, `array`, `function`, `class`, `instance`, `generator`, `thread`, `userdata`, `weakref`, plus host `any` and Capitalised host-class instances) and `function` / `generator function` signature parsing + argument checking (only widenings: `integer -> float`, named instance -> `instance`, anything -> `any`; `null` never silently satisfies another type); reserved Squirrel/Quirrel keywords cannot be binding names |
| `binding.rs` | Binding registry: host functions, generator functions (kept apart — a yielding frame is not a returning one), and host classes with typed fields, method signatures, optional constructor, and `extends` base resolution; functions and classes share one root namespace; manifest imports/classes verified against exact signatures |
| `watcher.rs` | Hot-reload watcher: content-hash + mtime/length stamps; mtime-only touches do not reload; `poll_fs` reports added/modified/removed |
| `queue.rs` | Bounded compile-request queue: per-module coalescing (newest hash, highest priority), priority + FIFO order, cancel |
| `sandbox.rs` | Sandbox limits (fuel, wall time, heap bytes, VM stack slots, call depth, live generators/coroutines, collection entries); zero is invalid, not unlimited; a manifest requesting more stack slots than the sandbox allows is refused, not shrunk |
| `budget.rs` | GC/stack budget model for the reference-counted VM: live-object/heap accounting, cycle-collector advice when allocations cross the manifest `gc_threshold`, stack slots pinned by suspended generators, fuel/time gates |
| `diagnostic.rs` | Maps raw compiler/runtime lines (both `file.nut:12:5: error: ...` and Squirrel-family `file.nut line = (12) column = (5) : error ...`) to TorkEngine diagnostics with stable codes (`TQR001` parse, `TQR002` type, `TQR003` binding, `TQR004` sandbox, `TQR005` runtime, `TQR006` generator/coroutine) |
| `host.rs` | `ScriptHost` facade: validates manifest + bindings + sandbox before queueing, watcher changes re-queue hot-reload modules (coalesced), queue draining records explicit per-module state |
| `ffi.rs` | Native VM boundary (see below) |
| `error.rs` | Typed errors, including `FeatureDisabled` and `NotImplemented` |

Scripts get no ambient access: a host function, generator, or
class exists for them only if registered in the
`BindingRegistry`, and a manifest whose declared imports/classes
do not match the registry exactly is refused before any compile
is queued.

## Native bridge and the `quirrel-ffi` feature

`native/tork_quirrel.h` declares the C ABI and
`native/tork_quirrel_bridge.cpp` implements it against the real
Quirrel VM public C API (`include/squirrel.h`): VM create with
stack slots + GC threshold / destroy, function, generator and
class registration, module load (compile + top-level run) with
sandbox limits + diagnostic callback, call by name (with integer
result), generator start/resume, and cycle collection
(`sq_collectgarbage`). The Rust `NativeVm` in `src/ffi.rs` wraps
it; `compile_module` creates a VM, loads the entry file and drops
the VM.

Sandbox surface: only the math and string standard libraries are
registered. No io/system/blob/datetime library is exposed, so
scripts get no ambient file or OS access; host capabilities
arrive only through the binding registry. Live generators are
capped by the sandbox limit in the bridge, and `call_int`
enforces the wall-clock budget after the call returns (Quirrel
has no pre-emptive fuel hook in its public C API, so fuel/heap
remain host-side budget accounting — stated, not hidden).

There is **no build-script stub and no silent fallback**:

- Feature off (default): VM entry points return
  `Error::FeatureDisabled`.
- Feature on (`--features quirrel-ffi`): `build.rs` compiles the
  bridge and links `libsquirrel.a`, `libsqstdlib.a` and
  `libquirrel-compiler.a` from `$TORK_QUIRREL_LIB_DIR`, with
  headers from `$TORK_QUIRREL_INCLUDE_DIR` (the pinned source
  checkout root). Missing env vars fail the build loudly with
  instructions.

Build the VM from the pinned source:

```sh
git clone https://github.com/GaijinEntertainment/quirrel
git -C quirrel checkout 8d091e3858e4cdfc33a5d52a6a12c417f683954f
cmake -S quirrel -B quirrel-build -DCMAKE_BUILD_TYPE=Release
cmake --build quirrel-build --target squirrel sqstdlib quirrel-compiler
export TORK_QUIRREL_LIB_DIR=$PWD/quirrel-build/lib
export TORK_QUIRREL_INCLUDE_DIR=$PWD/quirrel
cargo test --features quirrel-ffi
```

CI proof: `.github/workflows/native-quirrel.yml` (manual
dispatch, pinned `ubuntu-24.04`) builds the VM from the pinned
source, verifies the licence file and symbols, then runs the
host-layer suite plus `tests/native_vm.rs`, which compiles a
real `.nut` module, calls functions (42, class method 7),
resumes a generator (1, 2, 3) and runs the cycle collector.

## Honest limits

- Bytecode caching and static analysis are manifest capabilities
  only; the bridge compiles from source on load.
- Fuel/heap/call-depth are host-side budgets (see above), not
  pre-emptive VM enforcement.
- Registry/editor integration (module toggle entry) is handled
  outside this crate.

## Tests

```sh
export PATH=$HOME/.cargo/bin:$PATH
cargo test                           # host layer, feature off
cargo test --features quirrel-ffi    # + native VM smoke (needs env above)
```
