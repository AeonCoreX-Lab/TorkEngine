#!/usr/bin/env bash
# Headless harness for the TorkEngine editor plugin.
#
# Assembles a throwaway Godot project in a temp dir (harness.gd +
# project.godot + a copy of addons/tork_editor, so res://addons/...
# preloads resolve exactly as in a real project) and runs it with
# Godot headless. Nothing in the repo or the user's projects is
# touched. Set GODOT=/path/to/godot to override the binary.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
plugin_root="$(dirname "$here")"
godot="${GODOT:-$HOME/.cache/torkengine/godot-4.8/Godot_v4.8-stable_linux.x86_64}"

if [[ ! -x "$godot" ]]; then
	echo "Godot binary not found/executable: $godot (set GODOT=...)" >&2
	exit 2
fi

# Temp project under the cache dir, not /tmp: /tmp is a small
# tmpfs on the dev machine and fills with build scratch.
cache_base="${XDG_CACHE_HOME:-$HOME/.cache}/torkengine"
mkdir -p "$cache_base"
work="$(mktemp -d -p "$cache_base" harness.XXXXXX)"
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/addons"
cp -r "$plugin_root/addons/tork_editor" "$work/addons/"
cp "$here/harness.gd" "$work/harness.gd"
cat > "$work/project.godot" <<'EOF'
; Throwaway harness project assembled by tests/run_harness.sh.
config_version=5

[application]
config/name="TorkEditorHarness"

[editor_plugins]
enabled=PackedStringArray("res://addons/tork_editor/plugin.cfg")
EOF

"$godot" --headless --path "$work" --script res://harness.gd
