#!/bin/sh
# Headless smoke: version string + import + run the smoke project.
# Usage: scripts/smoke-headless.sh [path-to-engine-binary]
set -eu
cd "$(dirname "$0")/.."
BIN=${1:-$(ls upstream/bin/tork* upstream/bin/godot* 2>/dev/null | head -1)}
echo "binary: $BIN"
"$BIN" --headless --version
"$BIN" --headless --import --path examples/smoke || true
"$BIN" --headless --path examples/smoke --quit-after 5
echo "SMOKE_OK"
