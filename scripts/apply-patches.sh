#!/bin/sh
# Apply the TorkEngine patch layer + branding asset overlay to upstream/.
set -eu
cd "$(dirname "$0")/.."
for p in patches/*.patch; do
  echo "applying $p"
  git -C upstream apply --check "../$p"
  git -C upstream apply "../$p"
done
cp branding/splash.png upstream/main/splash.png
cp branding/app_icon.png upstream/main/app_icon.png
# Editor-internal logos: replace the Godot wordmarks with the TorkEngine
# mark, keeping each slot's original width/height (viewBox preserved,
# letterboxed by preserveAspectRatio).
sed 's|<svg |<svg width="187" height="69" preserveAspectRatio="xMidYMid meet" |' \
  branding/logo.svg > upstream/editor/icons/Logo.svg
sed 's|<svg |<svg width="100" height="24" preserveAspectRatio="xMidYMid meet" |' \
  branding/logo.svg > upstream/editor/icons/TitleBarLogo.svg
# Embed the Tork editor plugin sources into the editor binary
# (patch 0004 installs them into a project on first open, desktop
# and Android alike).
python3 scripts/embed-editor-plugin.py
echo "branding overlay applied"
grep -m1 '^name' upstream/version.py
grep -m1 '^short_name' upstream/version.py
grep -q 'TorkEngine' upstream/editor/icons/Logo.svg
grep -q 'TorkEngine' upstream/editor/icons/TitleBarLogo.svg
grep -q 'kTorkEditorPluginFiles' upstream/editor/tork_editor_plugin_embedded.gen.h
grep -q '"Tork"' upstream/editor/settings/editor_settings.cpp
