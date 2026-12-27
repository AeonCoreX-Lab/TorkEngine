#!/bin/sh
# Build the TorkEngine editor + release template for Linux arm64.
set -eu
cd "$(dirname "$0")/../upstream"
JOBS=${JOBS:-$(nproc)}
scons platform=linuxbsd target=editor arch=arm64 use_lld=yes -j"$JOBS" "$@"
scons platform=linuxbsd target=template_release arch=arm64 use_lld=yes -j"$JOBS" "$@"
ls -la bin/
