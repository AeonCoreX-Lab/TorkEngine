#!/bin/sh
# Build the TorkEngine editor for Linux (headless-capable binary).
# Requires: scons, gcc/g++ or clang, X11/Wayland dev libraries (see Godot docs).
set -eu
cd "$(dirname "$0")/../upstream"
JOBS=${JOBS:-$(nproc)}
scons platform=linuxbsd target=editor arch=x86_64 use_lld=yes -j"$JOBS" "$@"
ls -la bin/
