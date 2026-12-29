#!/usr/bin/env bash
# Render every Tork dock at desktop + phone width and save
# PNGs for visual inspection (see tests/screenshot.gd).
# Usage: tests/run_screenshots.sh [output-dir]
# Uses Xvfb when no display is available. Set GODOT=... to
# override the binary.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
plugin_root="$(dirname "$here")"
godot="${GODOT:-$HOME/.cache/torkengine/godot-4.8/Godot_v4.8-stable_linux.x86_64}"
out_dir="${1:-/tmp/tork-editor-shots}"

if [[ ! -x "$godot" ]]; then
	echo "Godot binary not found/executable: $godot (set GODOT=...)" >&2
	exit 2
fi

cache_base="${XDG_CACHE_HOME:-$HOME/.cache}/torkengine"
mkdir -p "$cache_base" "$out_dir"
work="$(mktemp -d -p "$cache_base" shots.XXXXXX)"
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/addons"
cp -r "$plugin_root/addons/tork_editor" "$work/addons/"
cp "$here/screenshot.gd" "$work/screenshot.gd"
cat > "$work/project.godot" <<'EOF'
; Throwaway screenshot project assembled by run_screenshots.sh.
config_version=5

[application]
config/name="TorkEditorScreenshots"
config/features=PackedStringArray("4.8", "GL Compatibility")

[rendering]
renderer/rendering_method="gl_compatibility"
EOF

if [[ -z "${DISPLAY:-}" ]] && command -v xvfb-run >/dev/null; then
	xvfb-run -a -s "-screen 0 1400x1000x24" \
		"$godot" --path "$work" --resolution 1280x900 \
		--script res://screenshot.gd -- "$out_dir"
else
	"$godot" --path "$work" --resolution 1280x900 \
		--script res://screenshot.gd -- "$out_dir"
fi
