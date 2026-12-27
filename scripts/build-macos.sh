#!/bin/sh
# Build the TorkEngine editor + release export template for macOS arm64
# (Apple Silicon). Requires Xcode command line tools and scons.
set -eu
cd "$(dirname "$0")/../upstream"
JOBS=${JOBS:-$(sysctl -n hw.ncpu)}
scons platform=macos target=editor arch=arm64 accesskit=no vulkan=no metal=yes -j"$JOBS" "$@"
scons platform=macos target=template_release arch=arm64 accesskit=no vulkan=no metal=yes -j"$JOBS" "$@"
ls -la bin/
