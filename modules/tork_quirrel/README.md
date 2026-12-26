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
dependencies, MIT (this crate). No Quirrel source is vendored,
copied, or linked yet.

## Licence (verified from the primary source)

- Upstream repository: <https://github.com/GaijinEntertainment/quirrel>
  (default branch `master`, checked 2026-12-26 at commit
  `8d091e3858e4cdfc33a5d52a6a12c417f683954f`; GitHub reports the
  licence as MIT).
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

`native/tork_quirrel.h` declares the C ABI for the future C++
bridge (VM create with stack slots + GC threshold / destroy,
function, generator and class registration, module load with
sandbox limits + diagnostic callback, call by name, generator
resume, cycle collection). The Rust declarations in `src/ffi.rs`
mirror it.

There is **no build-script stub and no silent fallback**:

- Feature off (default): VM entry points return
  `Error::FeatureDisabled`.
- Feature on (`--features quirrel-ffi`): until the real Quirrel
  C++ VM build/link lands, they return the typed
  `Error::NotImplemented("Quirrel VM compile/load ...")`.

## Honest limits (queued, not done)

- The Quirrel VM is **not built or linked**: no script actually
  compiles or runs through this module yet. Building/linking the
  C++ VM (CMake upstream; developed in the Dagor engine tree and
  synced to the standalone repository in batches), implementing
  the bridge `.cpp`, and wiring fuel/time/heap/stack enforcement
  plus the cycle collector into the native runtime are queued
  work.
- Bytecode caching and static analysis are manifest capabilities
  only; neither pipeline exists here yet.
- Registry/editor integration (module toggle entry) is handled
  outside this crate and is not part of this change.

## Tests

```sh
export PATH=$HOME/.cargo/bin:$PATH
cargo test                           # host layer, feature off
cargo test --features quirrel-ffi    # same suite, typed NotImplemented path
```
