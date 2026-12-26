# tork_modding — sandboxed modding layer (Rust)

Own implementation, zero dependencies, MIT. A mod is a **manifest**
(name / version / permissions) plus a program for a small
**deterministic stack bytecode VM**. Mods get no filesystem, network,
process, environment, time or randomness access — not by policy
checks on top of a general runtime, but structurally: the instruction
set has no such opcode, so a mod cannot even express those operations.
The only way out of the VM is a host call, and only to functions the
host explicitly registered in the whitelist.

## Security model

Three independent gates, all enforced before/at run time:

1. **Manifest + permission check.** `Manifest::parse` is strict
   (unknown/duplicate keys, bad name/version are errors). Declared
   permissions must be a subset of host policy
   (`Manifest::check_allowed`), otherwise the mod is refused as a
   whole — no silent partial grants. Asking for `filesystem`,
   `network`, `process`, `env`, `ffi`, `syscall`, etc. is a hard
   `ForbiddenPermission` error: those capabilities do not exist here
   and can never be granted.
2. **Assembler.** Unknown mnemonics are assemble errors, including
   escape attempts such as `syscall`, `open_file`, `net_connect`,
   `exec`, `getenv` (rejected with an explicit sandbox message).
3. **VM + host whitelist.** `Vm::validate` preflights every program:
   jump/call targets in range, locals/arities within limits, and
   every `host` call must name a registered function, with matching
   arity, gated by a permission the mod actually declared. The call
   site re-checks the whitelist, so skipping preflight does not help.
   A panicking host function is contained (`catch_unwind`) and
   reported as `HostError`, never unwound through the VM.

Resource limits (`Limits`, enforced on every run): **fuel**
(instruction budget; host calls cost extra), **operand-stack** depth,
**linear memory** cells (`alloc` growth cap + bounds-checked
`memload`/`memstore`), **call depth**, locals per frame, host-call
arity. Exceeding any limit is a clean `Error`, never a hang or OOM.

Determinism: `i64`-only arithmetic with checked overflow (division by
zero and overflow are errors, not wraps), no time/random/IO opcodes,
fuel counted in instructions. Same program + same host answers =
same result and same `fuel_used` on every run. (Host functions
themselves must be deterministic for the whole run to be.)

## Manifest format

```text
# comment
name = my_mod
version = 1.2.3
permissions = log, spawn_entity
entry = main
```

`name` (`[a-z0-9_-]`, 1–64 chars) and `version` (`MAJOR.MINOR.PATCH`)
are required; `permissions` defaults to none, `entry` to `main`.
Known permissions: `log`, `read_world`, `modify_world`,
`spawn_entity`, `ui`.

## Bytecode text format

One instruction per line, `;` or `#` comments, `label:` definitions,
case-insensitive mnemonics.

| Instruction | Meaning |
|---|---|
| `const N` (alias `push`) | push literal |
| `add sub mul div mod neg` | checked arithmetic |
| `eq ne lt le gt ge` | comparisons, push 0/1 |
| `and or not` | logical ops over truthiness, push 0/1 |
| `dup drop swap over` | stack shuffling |
| `load I` / `store I` | frame local `I` |
| `alloc` | pop `n`, grow memory by `n` cells, push base address |
| `memload` / `memstore` | pop address (store: value, then address) |
| `jmp L` / `jz L` / `jnz L` | jump / if false / if true (pops condition) |
| `call L [arity]` | top `arity` values become callee locals 0..arity |
| `ret` | return stack top (0 if empty); from entry frame, ends run |
| `host NAME arity` | whitelisted host call, pushes its return value |
| `halt` / `nop` | end run with stack top / do nothing |

A callee cannot pop below its stack floor, so it cannot consume its
caller's values. Falling off the end of the program halts with the
stack top.

## Usage

```rust
use std::collections::BTreeSet;
use tork_modding::{load_mod, HostRegistry, Limits, Permission};

let mut host = HostRegistry::new();
host.register("log_value", 1, Some(Permission::Log), |args| {
    println!("[mod log] {}", args[0]);
    Ok(0)
})?;

let allowed = BTreeSet::from([Permission::Log]); // host policy
let loaded = load_mod(manifest_text, source_text, &host, &allowed, Limits::default())?;
let outcome = loaded.run(&host, Limits::default())?; // value, fuel_used, host_calls
```

`cargo run --release --example demo` runs a sum-1..=10 mod end to end.

## Tests (19, all passing)

Arithmetic/comparison/logic program, loop summing 1..=10, recursive
fib(10) via `call`, determinism (identical outcome + fuel across
runs), fuel exhaustion stopping an infinite loop, whitelisted host
call with captured log output, sandbox-escape rejection at all three
gates (unregistered host function, forbidden mnemonics, forbidden
manifest permissions), manifest parse/permission-check and bad-input
rejection, host-permission gate at load time, end-to-end `load_mod`,
memory limit + out-of-bounds, call-depth limit on unbounded
recursion, stack overflow/underflow, clean division-by-zero/overflow,
panicking host function contained, assembler errors (unknown/duplicate
label, bad operand, empty program).

## Optional future backends (documented, not linked)

This crate deliberately links **neither** of these today; the VM
above is the only backend. If richer mod languages are ever wanted,
both were licence-checked on 2026-12-26 and are compatible with
keeping the same manifest/permission model in front of them:

- **Wasmtime** (WebAssembly) — licence **Apache-2.0 WITH
  LLVM-exception** (verified: crates.io package metadata,
  <https://crates.io/crates/wasmtime/versions>; Homebrew formula,
  <https://formulae.brew.sh/formula/wasmtime>). A future backend
  would have to keep WASI capabilities off by default and expose only
  the same whitelisted host functions, with fuel/memory limits mapped
  to Wasmtime's own resource controls.
- **LuaJIT** (Lua) — licence **MIT** (verified: Homebrew formula,
  <https://formulae.brew.sh/formula/luajit>; upstream README states
  "LuaJIT is free software, released under the MIT license"). A
  future backend would need the Lua standard library stripped to a
  safe subset (no `io`/`os`/`package`/`ffi`) plus instruction/memory
  hooks — Lua's default surface is far wider than this sandbox.

No code from either project was copied or ported; only the licence
facts above were checked.

## Honest limits

- **Not a general scripting language.** `i64` values only: no
  strings, floats, arrays/objects, closures or coroutines. The text
  format is assembly, meant as a target for a future compiler or for
  small hand-written logic mods, not as an authoring language.
- **Host functions are trusted Rust code.** The whitelist is the
  boundary: a registered function can do whatever it was written to
  do. Host code must validate arguments and must not hand mods raw
  filesystem/network/process access. Fuel bounds VM instructions,
  not time spent inside a host call — a blocking host function blocks
  the run.
- **No process/OS isolation.** This is an in-process sandbox. It
  stops mods from expressing forbidden operations and bounds their
  resources, but it is not a defence against a bug in the VM or host
  code itself, and offers no protection against side channels.
- **Manifest is a declaration, not proof.** There is no signing,
  provenance or version-compatibility negotiation yet; whoever loads
  mods decides which manifests to trust, and the permission check is
  only as meaningful as the host policy and host registrations.
- Memory is a flat `i64` cell array with manual `alloc`; there is no
  freeing, no per-mod persistence, and no mod-to-mod communication.
