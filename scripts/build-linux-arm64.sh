#!/bin/sh
# Build the TorkEngine editor for Linux arm64 (headless-capable).
# Serves arm64 Linux desktops and Snapdragon/MediaTek Googlebooks,
# whose pKVM Linux environment runs the native Linux editor.
# Requires: scons, gcc/g++ or clang, X11/Wayland dev libraries.
set -eu
cd "$(dirname "$0")/../upstream"
JOBS=${JOBS:-$(nproc)}
scons platform=linuxbsd target=editor arch=arm64 use_lld=yes -j"$JOBS" "$@"
ls -la bin/
