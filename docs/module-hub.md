# Tork Module Hub

Capability without mandatory complexity: the engine base stays
light, and a project downloads only the modules it enables. The
hub is the distribution layer on top of the module registry
(`modules/tork_modules`), the two-tier toggle
([module-toggles.md](module-toggles.md)) and the prebuilt
heavy-backend pack ([prebuilt.md](prebuilt.md)).

```text
Engine base (always present)
  -> Module index (manifests: hub/modules/*.toml)
  -> Resolver (dependencies, engine/platform, licence guards)
  -> tork.lock (exact versions + SHA-256 pins per project)
  -> Download-on-demand (only missing packs, checksum-verified)
  -> Offline cache (content-addressed; later installs need no network)
  -> Export (only enabled modules ship)
```

The core implementation is `modules/tork_hub` (Rust, zero
dependencies, modular: `manifest`, `resolver`, `lockfile`,
`cache`, `version`, `sha256`).

## Module manifest

One TOML file per module version in the index
(`hub/modules/<name>.toml`):

```toml
[module]
name = "tork_vehicle"
version = "0.1.0"
description = "Vehicle physics Gem"
licence = "MIT"
tier = "runtime"            # or "compile-time"
default_enabled = false
never_default = false       # true for restricted backends

[compatibility]
engine = "0.1.x"
platforms = ["linux-x86_64", "windows-x86_64", "android-arm64", "macos-arm64", "googlebook-x86_64", "googlebook-arm64"]

[dependencies]
tork_physics = ">=0.1.0"

[build]
distribution = "prebuilt"   # prebuilt | source | builtin
artifact = "tork-vehicle-linux-x64.tar.gz"
url = "https://example.invalid/tork-vehicle-linux-x64.tar.gz"
sha256 = "<64 hex chars>"
size_bytes = 123456
```

Rules enforced by the parser:

- `licence` is mandatory and non-empty (licence-first).
- A `prebuilt` module must carry a `sha256` checksum.
- `never_default = true` with `default_enabled = true` is
  refused. Restricted backends (FleX/XeSS class) are never
  defaults; default physics stays Jolt, daslang is the default
  scripting language with GDScript alongside.
- Unknown keys are an error, so a misspelled `never_default`
  cannot slip through.

Version requirements: `=`, `>=`, `>`, `<=`, `<`, `^`
(compatible), `~` (same minor), wildcards (`1.2.x`, `0.1`),
comma-separated combinations.

## Resolver

Given explicit requests, the resolver picks the highest version
satisfying every requirement (including transitive ones), checks
engine-version and platform compatibility, detects dependency
cycles and conflicts, and returns a deterministic install order
(dependencies first) plus the total download size.

A `never_default` module reached only through another module's
dependency is refused: restricted components require explicit
opt-in by the developer, never a side effect.

## Project lockfile (`tork.lock`)

Resolution output is pinned per project: engine version,
platform, and for every module the exact version, distribution,
artifact name, SHA-256 pin and dependency names. Every machine
and CI run installs identical bits. A prebuilt entry without a
checksum pin is invalid.

## Offline cache

Downloaded packs live in a content-addressed cache keyed by
their SHA-256 (`artifacts/<first-2-hex>/<digest>`), with cached
manifests beside them so resolution also works offline. Bytes
are verified against the manifest/lockfile pin before entering
the cache, and re-verified on every read, so a corrupted or
tampered cache entry is detected instead of installed.

## Editor: download on demand

The editor's **Tork Hub** dock reads the project's `tork.lock`
and the cache directory and shows, per locked module, whether it
is `cached`, needs `download`, or needs `no-download`
(builtin/source). Ticking a module in the Tork Modules panel,
resolving, and fetching only the missing packs is the intended
flow; unused modules are never downloaded, and exports ship only
enabled modules.

## Honest limits

- Integrity is SHA-256 checksum pinning (manifest + lockfile).
  **Publisher signatures are not implemented yet** and are not
  claimed; a signed index is future work.
- The hub core resolves, locks, caches and plans installs. The
  network fetcher and the hosted index service are not built yet;
  today the index is the in-repo `hub/modules/` manifests plus
  whatever the offline cache holds, and prebuilt packs come from
  the release assets described in [prebuilt.md](prebuilt.md).
- Sample manifests in `hub/modules/` describe the format with
  placeholder artifact URLs/checksums of the format example;
  real pack checksums are published with each release
  (`SHA256SUMS.txt`) and pinned into `tork.lock` at resolve time.
- Rollback is lockfile-based: keep the previous `tork.lock` and
  the cache can serve those exact packs offline. There is no
  separate rollback command yet.
