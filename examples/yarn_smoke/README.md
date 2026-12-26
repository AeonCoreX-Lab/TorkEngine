# Yarn Spinner smoke test

Headless proof that the pinned Yarn Spinner for Godot (GDScript)
addon loads in a TorkEngine (Godot 4.8) build and runs a compiled
dialogue end to end: line, options, chosen branch, completion.
This is a smoke test, not the Yarn integration itself: no editor
tooling, line/options presenters' UI, localisation, voice-over,
commands/functions binding, or export is exercised.

## Which Yarn Spinner? Two official integrations

| | GDScript (this smoke) | C# (documented, not run here) |
|---|---|---|
| Repo | `YarnSpinnerTool/YarnSpinner-Godot-GDScript` | `YarnSpinnerTool/YarnSpinner-Godot` |
| Licence | Yarn Spinner Public License v1.0 (YSPL) | MIT |
| Latest | plugin 3.3.2 at pinned commit (docs describe 3.3.3; no 3.3.x tag/release in the public repo) | v0.3.23 (2026-10-06), source only, no release assets |
| Godot | 4.6+ per upstream docs, standard and .NET builds — our 4.8 pin is in range | sample targets Godot.NET.Sdk 4.7.2; 4.8 compatibility not stated upstream |
| Needs | standard Godot build; `ysc` compiler at import time | .NET Godot build + NuGet packages |
| Status | **alpha** upstream: "do not ship yet", shipping projects are directed to the C# version | beta/WIP upstream |

The GDScript version is smoked because it is the one that can
actually run on TorkEngine's standard Godot 4.8 build: this repo
has no .NET/mono engine build, so the C# integration cannot be
run-verified here at all. That is a verification choice, not a
shipping recommendation — upstream's own guidance is the
opposite for shipped games, and the alpha warning stands.

## Pin

| | |
|---|---|
| Upstream | https://github.com/YarnSpinnerTool/YarnSpinner-Godot-GDScript |
| Commit | `a89f451983ba4087432a3ac30548c0704c31997a` (2026-11-29, main HEAD when verified) |
| Version | `plugin.cfg` reports 3.3.2 |
| Licence | YSPL v1.0 (see below) |
| Godot | 4.6+ per upstream docs |
| Archive SHA-256 | `e97b3e413f959f51c9b498b13581ce85999822eeda5bb269811bbb4912eb5b3a` |

Verified 2026-12-26 against the upstream repo and official docs
(yarnspinner.dev). There is no 3.3.x release to pin, so the pin
is the exact commit; the SHA-256 was computed from its codeload
archive locally. GitHub may regenerate archive bytes for the
same commit — if verification fails, re-check the commit
contents upstream before changing the checksum.

### Licence terms that shape this example (YSPL v1.0)

- Commercial games are allowed, with **visible credit** and a
  **copy of the licence** shipped.
- The unmodified source must **not be redistributed standalone**
  — so the addon is never vendored in this repo. Tools telling
  the user to install it from upstream are explicitly allowed;
  `fetch_yarn.sh` is that mechanism, and it installs the licence
  copy next to the addon (upstream keeps `LICENSE.md` at the
  repo root, outside the addon folder).
- Public forks must be genuinely modified, free, same-licence,
  and not a rival product; building a competing dialogue tool
  from it is forbidden, as is AI training on the code. This
  smoke was written from the official docs/API reference only.

## Run

```sh
cd examples/yarn_smoke
./fetch_yarn.sh                      # download + verify + install addon
./fetch_yarn.sh --check              # verify an existing install (offline)

# Dialogue compilation needs the Yarn compiler. The free addon
# bundles no compiler binary (the paid Plus build does), so the
# importer falls back to the ysc .NET tool. The pinned addon
# requires ysc 3.3.4 or later, which needs the .NET 9 SDK:
dotnet tool install -g YarnSpinner.Console --version 3.3.4
# (ysc must be on PATH, typically ~/.dotnet/tools)

godot --headless --import --path .   # compiles smoke.yarnproject via ysc
godot --headless --path . --quit-after 300
```

Use the TorkEngine binary in place of `godot` when testing our
own build. Offline: point `TORK_YARN_ZIP` at a local copy of the
archive; the checksum is still verified. Downloads are cached
under `~/.cache/torkengine/` (`TORK_CACHE` overrides).

Import side effects (upstream importer behaviour, observed
2026-12-26): it generates `smoke.ysls.json`, adds a `definitions`
entry pointing at it into `smoke.yarnproject`, and writes
`*.import` files. Those are generated files; delete them and
restore the one-line `smoke.yarnproject` to return to the
committed state.

## What the smoke does

`main.gd` (test harness only; engine code is Rust) checks, in
order:

1. `addons/yarn_spinner/plugin.cfg` exists and reports 3.3.2.
2. The runner and signal-presenter scripts load (by path, called
   dynamically — the harness still parses when the addon is
   absent).
3. The compiled `smoke.yarnproject` resource loads. If import
   could not compile it (no `ysc` at import time), the smoke
   reports SKIPPED with that reason instead of a false pass.
4. `dialogue.yarn` runs from node `Start` through
   `YarnSignalPresenter`: first line received, two options
   presented, option 0 ("Choose tea") chosen, branch line and
   closing line received, `dialogue_completed` fired.

## Markers and exit codes

Grep the marker, not just the exit code:

| Marker | Meaning | Exit |
|---|---|---|
| `YARN_SMOKE_OK version=3.3.2 lines=3 options=2 branch=tea` | Addon present, dialogue ran | 0 |
| `YARN_SMOKE_SKIPPED reason=...` | Addon not fetched, or project uncompiled (ysc missing at import) | 0, or 1 if `TORK_YARN_REQUIRED=1` |
| `YARN_SMOKE_FAILED reason=...` | Addon present but broken (version mismatch, scripts failed, dialogue stuck/wrong) | 1 |

CI that has run the fetch + import steps should set
`TORK_YARN_REQUIRED=1` so a missing addon cannot pass silently
as a skip.

## Verification status and honest limits

- **Run-verified 2026-12-26** on official Godot 4.8-stable
  (`4.8.stable.official.6b1d9928d`, the same commit TorkEngine
  pins) headless, Linux x86_64, with `ysc` 3.3.4 (.NET 9):
  `YARN_SMOKE_OK`, plus the SKIPPED path with and without
  `TORK_YARN_REQUIRED=1`. Re-run on the branded TorkEngine
  binary is still queued.
- The addon is **alpha** and upstream says not to ship it yet;
  this smoke proves it loads and runs a trivial dialogue on
  4.8, nothing about production readiness.
- Headless uses the dummy rendering driver: presenter UI,
  editor plugin screens, and export behaviour are untested.
- The C# integration (MIT) remains the upstream-recommended
  shipping path but needs a .NET engine build TorkEngine does
  not have, and its 4.8 compatibility is unstated upstream.
- `ysc` has no official Linux binary release (Windows/macOS
  only); on Linux it is the .NET tool, requiring .NET 9.
