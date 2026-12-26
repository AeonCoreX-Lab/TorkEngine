#!/bin/sh
# Fetch the pinned Yarn Spinner for Godot (GDScript) addon into
# this smoke project.
#
# The addon is NOT vendored in the TorkEngine repo, and under its
# licence it must not be: the GDScript integration is under the
# Yarn Spinner Public License v1.0 (YSPL), which forbids
# redistributing the unmodified source standalone, but explicitly
# allows tools to tell the user to install it from upstream. This
# script is that mechanism: it downloads the official archive,
# verifies its SHA-256, and installs addons/yarn_spinner/ next to
# this script (git-ignored via examples/*/addons/), together with
# a copy of the upstream licence, which YSPL requires to ship.
#
# Pin (verified 2026-12-26 against the upstream repo + docs):
#   repo    https://github.com/YarnSpinnerTool/YarnSpinner-Godot-GDScript
#   commit  a89f451983ba4087432a3ac30548c0704c31997a (2026-11-29)
#   version plugin.cfg reports 3.3.2. Upstream docs describe
#           3.3.3 (2026-11-19) but the public repo has no 3.3.x
#           tag or release (latest tagged prerelease is
#           v3.2.0-alpha8), so the pin is this exact commit.
#   licence Yarn Spinner Public License v1.0 (YSPL): commercial
#           games allowed with visible credit + licence copy; no
#           standalone redistribution of unmodified source; no
#           competing dialogue tool; no AI training on the code.
#   Godot   4.6+ per upstream docs (standard and .NET builds), so
#           TorkEngine's Godot 4.8 pin is inside the stated range.
#   status  ALPHA upstream: "do not ship yet" — upstream directs
#           shipping projects to the C# integration. This smoke
#           exists to verify the GDScript path on our pin; see
#           README.md for the C# alternative and why it cannot be
#           run-verified here.
#
# The SHA-256 below was computed from the codeload archive of the
# pinned commit on 2026-12-26. GitHub may regenerate archive bytes
# (compression metadata) for the same commit; if verification
# fails, re-check the commit contents upstream before changing
# the checksum, and prefer a local copy via TORK_YARN_ZIP.
#
# Dialogue compilation additionally needs the Yarn compiler:
# the free addon bundles no compiler binary (the paid Plus build
# does) and falls back to the `ysc` .NET tool
# (dotnet tool install -g YarnSpinner.Console --version 3.3.4,
# needs the .NET 9 SDK). Without it, import leaves the
# .yarnproject uncompiled and the smoke reports SKIPPED.
#
# Usage:
#   ./fetch_yarn.sh           download (or reuse cache) + install
#   ./fetch_yarn.sh --check   verify an existing install, no network
#
# Offline mirror: set TORK_YARN_ZIP=/path/to/zip to install from
# a local copy; the checksum is still verified.
set -eu
cd "$(dirname "$0")"

VERSION="3.3.2"
COMMIT="a89f451983ba4087432a3ac30548c0704c31997a"
ZIP_NAME="yarn-gdscript-${COMMIT}.zip"
URL="https://codeload.github.com/YarnSpinnerTool/YarnSpinner-Godot-GDScript/zip/${COMMIT}"
SHA256="e97b3e413f959f51c9b498b13581ce85999822eeda5bb269811bbb4912eb5b3a"
DEST="addons/yarn_spinner"
CACHE_DIR="${TORK_CACHE:-$HOME/.cache/torkengine}"
CACHED_ZIP="$CACHE_DIR/$ZIP_NAME"

sha256_of() {
	if command -v sha256sum >/dev/null 2>&1; then
		sha256sum "$1" | cut -d' ' -f1
	elif command -v shasum >/dev/null 2>&1; then
		shasum -a 256 "$1" | cut -d' ' -f1
	else
		echo "error: need sha256sum or shasum to verify the download" >&2
		exit 1
	fi
}

check_install() {
	if [ ! -f "$DEST/plugin.cfg" ] || [ ! -f "$DEST/dialogue_runner.gd" ]; then
		echo "YARN_FETCH_CHECK_MISSING $DEST not installed; run ./fetch_yarn.sh" >&2
		return 1
	fi
	if ! grep -q "version=\"$VERSION\"" "$DEST/plugin.cfg"; then
		echo "YARN_FETCH_CHECK_VERSION_MISMATCH expected version=\"$VERSION\" in $DEST/plugin.cfg" >&2
		return 1
	fi
	if [ ! -f "$DEST/LICENSE.md" ]; then
		echo "YARN_FETCH_CHECK_NO_LICENCE $DEST/LICENSE.md missing (YSPL copy must ship)" >&2
		return 1
	fi
	echo "YARN_FETCH_CHECK_OK version=$VERSION commit=$COMMIT"
}

if [ "${1:-}" = "--check" ]; then
	check_install
	exit 0
fi

command -v unzip >/dev/null 2>&1 || {
	echo "error: unzip is required" >&2
	exit 1
}

# Obtain the zip: local override, verified cache, or download.
ZIP=""
if [ -n "${TORK_YARN_ZIP:-}" ]; then
	ZIP="$TORK_YARN_ZIP"
	echo "using local zip: $ZIP"
elif [ -f "$CACHED_ZIP" ] && [ "$(sha256_of "$CACHED_ZIP")" = "$SHA256" ]; then
	ZIP="$CACHED_ZIP"
	echo "using verified cache: $ZIP"
else
	mkdir -p "$CACHE_DIR"
	echo "downloading $URL"
	if command -v curl >/dev/null 2>&1; then
		curl -fL --retry 3 -o "$CACHED_ZIP.part" "$URL"
	elif command -v wget >/dev/null 2>&1; then
		wget -O "$CACHED_ZIP.part" "$URL"
	else
		echo "error: need curl or wget" >&2
		exit 1
	fi
	mv "$CACHED_ZIP.part" "$CACHED_ZIP"
	ZIP="$CACHED_ZIP"
fi

ACTUAL="$(sha256_of "$ZIP")"
if [ "$ACTUAL" != "$SHA256" ]; then
	echo "error: SHA-256 mismatch for $ZIP" >&2
	echo "  expected $SHA256" >&2
	echo "  actual   $ACTUAL" >&2
	echo "Refusing to install. If GitHub regenerated the archive for" >&2
	echo "the same commit, re-verify the commit upstream first." >&2
	exit 1
fi
echo "sha256 verified: $SHA256"

# Extract to a temp dir and validate the layout before touching DEST.
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT INT TERM
unzip -q -o "$ZIP" -d "$TMP" </dev/null
SRC="$TMP/YarnSpinner-Godot-GDScript-$COMMIT"
for f in LICENSE.md addons/yarn_spinner/plugin.cfg addons/yarn_spinner/dialogue_runner.gd; do
	if [ ! -f "$SRC/$f" ]; then
		echo "error: zip layout unexpected, $f missing" >&2
		exit 1
	fi
done

# Replace DEST only if it is absent, empty, or a previous Yarn
# Spinner install; never delete a directory that is something else.
if [ -d "$DEST" ] && [ -n "$(ls -A "$DEST")" ]; then
	if [ ! -f "$DEST/plugin.cfg" ] || [ ! -f "$DEST/dialogue_runner.gd" ]; then
		echo "error: $DEST exists and is not a Yarn Spinner install; refusing to overwrite" >&2
		exit 1
	fi
	rm -rf "$DEST"
fi
mkdir -p addons
cp -R "$SRC/addons/yarn_spinner" "$DEST"
# YSPL requires the licence text to accompany the addon; upstream
# keeps it at the repo root, outside the addon folder.
cp "$SRC/LICENSE.md" "$DEST/LICENSE.md"

check_install
echo "YARN_FETCH_OK installed $DEST (Yarn Spinner GDScript $VERSION, $COMMIT)"
echo "Next: godot --headless --import --path . && godot --headless --path . --quit-after 120"
echo "Note: compiling dialogue.yarn needs the ysc .NET tool on PATH (see README.md)."
