#!/bin/sh
# Build the official TorkEngine Android editor APK (arm64 + x86_64).
#
# Prerequisites: JDK 17, Android SDK (ANDROID_HOME set) with the NDK version
# pinned by upstream (platform/android/detect.py), SCons, Python 3 + Pillow.
# Upstream must already be fetched and patched:
#   scripts/fetch-upstream.sh && scripts/apply-patches.sh
#
# Output: upstream/bin/android_editor.apk (debug-signed unless release
# signing is configured upstream-style; see docs/android-editor.md).
set -eu
cd "$(dirname "$0")/.."

python3 scripts/brand-android-editor.py

cd upstream
# Swappy frame pacing is required by the Android build; fetch the pinned
# upstream copy (no-op if already installed).
python3 misc/scripts/install_swappy_android.py || true
for arch in arm64 x86_64; do
  echo "=== scons android editor $arch ==="
  scons platform=android target=editor arch="$arch" \
    production=yes optimize=speed debug_symbols=no \
    "${SCONS_CACHE:+cache_path=$SCONS_CACHE}" -j"$(nproc 2>/dev/null || echo 4)"
done

cd platform/android/java
./gradlew generateGodotEditor
ls -la ../../../bin/
echo "ANDROID EDITOR BUILD OK"
