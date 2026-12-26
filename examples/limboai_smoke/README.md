# LimboAI smoke test

Headless proof that the pinned LimboAI addon loads in a TorkEngine
(Godot 4.8) build, a behavior tree ticks against a blackboard,
and a hierarchical state machine transitions on an event. This is
a smoke test, not the LimboAI integration itself: no editor
authoring, visual debugger, custom tasks, animation tasks, or
export is exercised.

## Pin

| | |
|---|---|
| Upstream | https://github.com/limbonaut/limboai |
| Version | 1.9.0, tag `v1.9.0` (published 2026-12-12) |
| Commit | `65dc1ac65c48bc7f283e3891a579eccbd1b4c209` |
| Licence | MIT (`LICENSE.md` ships in the addon; logo under separate `LOGO_LICENSE.md`) |
| Godot | 1.9.x requires Godot 4.8+ per upstream; `.gdextension` sets `compatibility_minimum = "4.8"`. TorkEngine pins Godot 4.8 |
| Release zip SHA-256 | `c518d61e2d9e4e8a1224eb2f92181af6ad3f4f407948db5b584e9c1cc435da53` |

Verified 2026-12-26 against the upstream repo, its compatibility
table and the GitHub releases API; the SHA-256 is the API digest
for `limboai+v1.9.0.gdextension-4.8.zip`, confirmed against a
local download. The zip does not embed the commit hash, so the
binding pin is tag + SHA-256; the commit is recorded for source
builds. Note the version line matters: 1.8.x targets Godot
4.6/4.7 and breaks on 4.8's new dock system — do not downgrade
the pin below 1.9.0 on our engine.

LimboAI is a compile-time module in the two-tier module system
(`docs/module-toggles.md`): off means not built/shipped at all.
It is **not vendored** in this repo — `addons/` here is
git-ignored and populated by the fetch script. The GDExtension
exposes GDScript; C# needs the upstream module build (custom
engine), which TorkEngine does not use.

## Run

```sh
cd examples/limboai_smoke
./fetch_limboai.sh                   # download + verify + install addon
./fetch_limboai.sh --check           # verify an existing install (offline)
godot --headless --import --path .   # one-time import
godot --headless --path . --quit-after 60
```

Use the TorkEngine binary in place of `godot` when testing our
own build. Offline: point `TORK_LIMBOAI_ZIP` at a local copy of
the release zip; the checksum is still verified. Downloads are
cached under `~/.cache/torkengine/` (`TORK_CACHE` overrides).

## What the smoke does

`main.gd` (test harness only; engine code is Rust) checks, in
order:

1. `addons/limboai/bin/limboai.gdextension` exists and the native
   classes (`BTPlayer`, `BehaviorTree`, `Blackboard`,
   `BTSequence`, `BTCheckVar`, `LimboHSM`, `LimboState`) are
   registered (ClassDB lookup — the script never names them
   directly, so it still parses when the addon is absent).
2. `version.txt` reports `v1.9.0`.
3. A `Blackboard` variable round-trips (`counter = 41`).
4. A code-built tree `Sequence[CheckVar(counter == 41),
   AlwaysSucceed]` ticks via `BTPlayer` in MANUAL update mode
   and reports `SUCCESS`; after `counter = 0` and `restart()` it
   reports `FAILURE`. (Code-built trees need
   `set_scene_root_hint`, which the harness sets.)
5. A `LimboHSM` with `Idle`/`Patrol` states transitions on
   `dispatch(&"go")`.

## Markers and exit codes

Grep the marker, not just the exit code:

| Marker | Meaning | Exit |
|---|---|---|
| `LIMBOAI_SMOKE_OK version=v1.9.0 ...` | Addon present and working | 0 |
| `LIMBOAI_SMOKE_SKIPPED reason=...` | Addon not fetched yet | 0, or 1 if `TORK_LIMBOAI_REQUIRED=1` |
| `LIMBOAI_SMOKE_FAILED reason=...` | Addon present but broken (class not registered, version mismatch, BT/HSM failure) | 1 |

CI that has run the fetch step should set
`TORK_LIMBOAI_REQUIRED=1` so a missing addon cannot pass
silently as a skip.

## Verification status and honest limits

- **Run-verified 2026-12-26** on official Godot 4.8-stable
  (`4.8.stable.official.6b1d9928d`, the same commit TorkEngine
  pins) headless, Linux x86_64: `LIMBOAI_SMOKE_OK`, plus the
  SKIPPED path with and without `TORK_LIMBOAI_REQUIRED=1`.
  Re-run on the branded TorkEngine binary is still queued.
- Headless uses the dummy rendering driver: this proves the
  GDExtension loads and BT/HSM logic runs, not editor behaviour.
  The visual editor/debugger (which broke on 4.8 in the 1.8.x
  line) needs an editor check before claiming more.
- Android/Windows/macOS/Web/iOS binaries ship in the same zip
  but were not run here.
- Prebuilt upstream binaries are used for the smoke. Building
  LimboAI from the pinned commit remains the preferred long-term
  path for shipped builds, e.g. for macOS signing.
