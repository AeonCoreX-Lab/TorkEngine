# tork_lua — optional Lua scripting module (Rust)

Optional **compile-time tier** Lua scripting for TorkEngine. Lua is
not TorkEngine's default scripting path: the interpreter is linked
only when a project enables this crate's `lua` Cargo feature
(off by default), which is a build decision, not a runtime toggle.

- Feature **off** (default): zero dependencies. The host layer —
  script manifest, host-function whitelist registry, sandbox
  limits/policy, typed boundary values — still validates everything
  (editor/tooling use), and execution entry points return
  `Error::FeatureDisabled`. There is no silent stub success.
- Feature **on** (`--features lua`): a real Lua 5.4 interpreter
  runs scripts in a sandbox (below). Verified locally with
  `mlua 0.10.5` + vendored Lua 5.4.7 sources (`lua-src`), statically
  linked; no system Lua installation is needed.

## Licence (verified from primary sources, 2026-12-26)

- **Lua** — <https://www.lua.org/license.html>: "Lua is free
  software distributed under the terms of the MIT license";
  copyright © 1994–2026 Lua.org, PUC-Rio. The only requirement is
  including the copyright notice in the product or its
  documentation — this section is that notice for this module, and
  a shipped game must carry it too.
- **mlua** (Rust bindings) — MIT (`license = "MIT"` in the crate
  manifest; `LICENSE` in the crate states mlua/rlua are distributed
  under the MIT license). Repository: <https://github.com/mlua-rs/mlua>.
- **lua-src** (vendored Lua C sources used by mlua's `vendored`
  feature) — MIT.
- This crate (`tork_lua`) — MIT.

## What is implemented

Modular `src/`, one concern per file:

| File | Role |
| --- | --- |
| `manifest.rs` | Strict script-module manifest (`name`, `version`, `entry`, `sources`, `imports`); unknown/duplicate keys, path traversal, non-`.lua` sources are errors |
| `binding.rs` | Host-function whitelist: declaration with arity range, duplicate/reserved-name rejection, manifest import verification |
| `sandbox.rs` | Sandbox policy: denied libraries, removed globals, reserved names, identifier rules |
| `limits.rs` | `SandboxLimits` (instructions, hook interval, memory, source/args/table/string caps); zero is invalid, not unlimited |
| `value.rs` | Typed boundary value `ScriptValue` (`Nil`/`Bool`/`Integer`/`Number`/`String`/`List`/`Table`); Lua 5.4 integer vs float distinction preserved |
| `host.rs` | `ScriptHost` facade, identical API with the feature on or off |
| `runtime.rs` | Real Lua 5.4 VM via mlua (feature `lua` only): sandboxed setup, host-function registration, `load_script`/`eval`/`call`, value conversion, typed error mapping |
| `error.rs` | Typed errors (`FeatureDisabled`, `Syntax`, `Runtime`, `InstructionLimit`, `MemoryLimit`, `Conversion`, `Arity`, ...) |

### Sandbox (feature on)

- Only the `table`, `string`, `math`, `utf8`, and `coroutine`
  standard libraries are loaded. **`os`, `io`, `package`, and
  `debug` are never loaded**, and VM creation fails if any of them
  is somehow present afterwards.
- Dangerous base globals are removed: `require`, `load`,
  `loadstring`, `loadfile`, `dofile`, `collectgarbage`, `print`,
  `_G`. Scripts get no filesystem, process, environment, or
  module-loading access, and cannot load precompiled bytecode
  (text source only; bytecode chunks are rejected up front).
- **Host-function whitelist**: a script can call a host function
  only if it was declared in the `BindingRegistry` *and* an
  implementation was registered; a manifest importing an
  undeclared or unregistered function is refused before loading.
  Reserved names (denied libraries, base functions, Lua keywords)
  can never be registered, so a host function cannot shadow or
  resurrect a removed capability. Arity is enforced on every call.
- **Instruction limit**: a debug hook fires every
  `hook_interval` VM instructions and aborts the chunk/call with
  `Error::InstructionLimit` once `max_instructions` is exceeded
  (overshoot is at most one hook interval). The budget resets per
  load/eval/call, and the VM remains usable after an abort.
- **Memory limit**: mlua's allocator cap (`set_memory_limit`)
  bounds bytes allocated inside the Lua state;
  `Error::MemoryLimit` on excess.
- Values crossing the boundary are converted with depth/entry/
  string caps; functions, userdata, threads, cyclic/mixed/sparse
  tables, and non-UTF-8 strings are `Error::Conversion`, never
  leaked handles.

### Usage

```rust
use tork_lua::{BindingRegistry, HostBinding, SandboxLimits,
               ScriptHost, ScriptManifest, ScriptValue};

let mut reg = BindingRegistry::new();
reg.declare(HostBinding::exact("log", 1)?)?;
let mut host = ScriptHost::new(reg, SandboxLimits::default())?;
host.register_host_function("log", |args| {
    println!("[lua] {:?}", args[0]);
    Ok(ScriptValue::Nil)
})?;
let manifest = ScriptManifest::parse(
    "name = demo\nversion = 0.1.0\nentry = main.lua\nimports = log\n")?;
host.load_manifest_entry(&manifest,
    "function greet(name) log('hello ' .. name) return #name end")?;
let n = host.call("greet", &[ScriptValue::String("TorkEngine".into())])?;
```

See `examples/demo.rs` (runs in both feature modes).

## Tests

```sh
export PATH=$HOME/.cargo/bin:$PATH
cargo test                # host layer, zero dependencies
cargo test --features lua # + real Lua 5.4 runtime/sandbox tests
```

Runtime tests cover: real script execution with typed values and
whitelisted host calls, absence of `os`/`io`/`package`/`debug`/
`require`/`load`/`print` globals, instruction-limit abort of an
infinite loop (VM usable afterwards), memory-limit abort, and
typed syntax/runtime/arity/conversion/bytecode errors.

## Honest limits

- The instruction hook counts Lua VM instructions only. A host
  function that blocks (or loops in Rust) is not interrupted by it,
  and there is no wall-clock timeout yet — host functions must be
  bounded by the game itself.
- One VM per `ScriptHost`, single-threaded (`!Send` without mlua's
  `send` feature, which is not enabled). No per-script isolated
  environments: scripts loaded into one host share globals, so
  untrusted modules that must not see each other need separate
  hosts. Coroutine-based async and userdata/class bindings are not
  exposed; scripts communicate through plain typed values and
  whitelisted functions only, and return a single value (use a
  table for multiple results). Empty tables convert to
  `ScriptValue::Table(vec![])`.
- No hot-reload watcher, debugger, REPL, or editor/registry
  integration in this crate; module-toggle/registry wiring is
  handled outside it and is not part of this change.
- `string.rep`-style single huge allocations are bounded by the
  memory cap, but allocation *rate* (GC pressure) is not separately
  limited beyond the instruction budget.
