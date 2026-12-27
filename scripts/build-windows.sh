#!/bin/sh
# Build the TorkEngine editor + release export template for Windows x86_64.
# Requires MSVC (GitHub windows-2022 runner) and scons.
set -eu
cd "$(dirname "$0")/../upstream"
JOBS=${JOBS:-4}
scons platform=windows target=editor arch=x86_64 d3d12=no accesskit=no -j"$JOBS" "$@"
scons platform=windows target=template_release arch=x86_64 d3d12=no accesskit=no -j"$JOBS" "$@"
ls -la bin/
