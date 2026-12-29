#!/bin/sh
# Regenerate the checked-in Faust Rust output from dsp/*.dsp.
# Build-time only: the Faust compiler (LGPL-2.1-or-later) is
# never linked into or shipped with the engine; generated
# code licence follows the input files (see docs/chunk-d.md).
# This script refuses generated metadata declaring a GPL
# library function, so a future .dsp edit cannot silently
# turn the generated file copyleft.
set -eu
cd "$(dirname "$0")/.."
FAUST="${FAUST:-faust}"
command -v "$FAUST" >/dev/null || { echo "faust compiler not found (set FAUST=)" >&2; exit 1; }
mkdir -p src/faust_generated
"$FAUST" -lang rust -cn LeavesDsp -o src/faust_generated/leaves.rs dsp/leaves.dsp
"$FAUST" -lang rust -cn WaterDsp -o src/faust_generated/water.rs dsp/water.dsp
for f in src/faust_generated/leaves.rs src/faust_generated/water.rs; do
    if grep -E 'license", r"GPL|licence", r"GPL' "$f" >/dev/null; then
        echo "REFUSED: $f declares a GPL library function" >&2
        exit 1
    fi
done
echo "generated: src/faust_generated/leaves.rs src/faust_generated/water.rs"
