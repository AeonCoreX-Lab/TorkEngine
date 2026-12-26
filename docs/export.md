# Export pipeline

Native first: Android + Windows/Linux. Web only for light demos —
heavy simulation needs native power (browser overhead is real).

## Presets

`examples/smoke/export_presets.cfg` carries Linux, Windows Desktop
and Android (arm64) presets with GDExtension support on. Game projects
copy this file and adjust package name/version/paths.

## Local export

```sh
scripts/build-ecs.sh                 # Rust ECS library for this OS
scripts/install-ecs.sh examples/smoke
scripts/export.sh Linux              # or "Windows Desktop" / Android
```

`scripts/export.sh` downloads the official Godot 4.8 export templates
once into `~/.local/share/godot/export_templates/4.8.stable/`, imports
the project, then runs `--export-release`. Android additionally needs
the Android SDK + a debug keystore configured in editor settings
(`export/android/debug_keystore`); CI does this automatically.

## CI

`.github/workflows/export.yml` (manual dispatch) builds the Rust ECS
library, installs templates, and exports Linux + Windows artifacts;
the Android job sets up JDK/Android SDK, generates a debug keystore,
cross-builds the ECS library for arm64 and exports the APK.
`.github/workflows/build-linux.yml` builds the full TorkEngine editor
from pinned upstream + patches and runs the headless smoke.

Honest limits: exports are verified as produced artifacts in CI;
real-phone install/playtest is still a manual step.
