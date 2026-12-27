#!/bin/sh
# Export the smoke project for one preset (Linux | "Windows Desktop" | Android).
# Downloads official 4.8 export templates once if missing.
set -eu
cd "$(dirname "$0")/.."
PRESET=${1:-Linux}
BIN=${GODOT_BIN:-$(ls upstream/bin/tork* upstream/bin/godot* 2>/dev/null | head -1)}
TPL_DIR="$HOME/.local/share/godot/export_templates/4.8.stable"
if [ ! -d "$TPL_DIR" ]; then
  mkdir -p "$TPL_DIR"
  curl -fsSL --retry 3 -o /tmp/templates.tpz \
    https://github.com/godotengine/godot/releases/download/4.8-stable/Godot_v4.8-stable_export_templates.tpz
  unzip -o -q /tmp/templates.tpz -d /tmp/tpz && cp -r /tmp/tpz/templates/* "$TPL_DIR/"
fi
mkdir -p examples/smoke/build/linux examples/smoke/build/windows examples/smoke/build/android examples/smoke/build/macos
"$BIN" --headless --import --path examples/smoke || true
case "$PRESET" in
  Linux) OUT=$PWD/examples/smoke/build/linux/tork-smoke.x86_64 ;;
  "Windows Desktop") OUT=$PWD/examples/smoke/build/windows/tork-smoke.exe ;;
  Android) OUT=$PWD/examples/smoke/build/android/tork-smoke.apk ;;
  macOS) OUT=$PWD/examples/smoke/build/macos/tork-smoke.zip ;;
  *) echo "unknown preset: $PRESET" >&2; exit 1 ;;
esac
"$BIN" --headless --path examples/smoke --verbose --export-release "$PRESET" "$OUT"
ls -la "$OUT"
