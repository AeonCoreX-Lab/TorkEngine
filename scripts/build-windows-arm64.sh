#!/bin/sh
# Build the TorkEngine editor + release export template for Windows arm64.
set -eu
cd "$(dirname "$0")/../upstream"
JOBS=${JOBS:-4}
scons platform=windows target=editor arch=arm64 d3d12=no accesskit=no -j"$JOBS" "$@"
scons platform=windows target=template_release arch=arm64 d3d12=no accesskit=no -j"$JOBS" "$@"
ls -la bin/
