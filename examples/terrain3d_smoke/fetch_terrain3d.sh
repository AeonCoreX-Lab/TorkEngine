#!/bin/sh
# Fetch the pinned Terrain3D addon into this smoke project.
#
# Terrain3D is NOT vendored in the TorkEngine repo. This script
# downloads the official upstream release zip, verifies its SHA-256,
# and installs addons/terrain_3d/ next to this script (git-ignored).
#
# Pin (docs/step-b-verification.md, verified 2026-12-26):
#   repo    https://github.com/TokisanGames/Terrain3D
#   tag     v1.1.0-stable
#   commit  629bbd65526bbdc3d1aa371840c7028055c30b02
#   licence MIT (LICENSE.txt ships inside the addon; keep it)
#   Godot   4.5-4.8+ (compatibility_minimum = 4.5 in the
#           .gdextension, no maximum; TorkEngine pins Godot 4.8)
#
# The SHA-256 below is the real digest of the release asset: read
# from the GitHub releases API (asset "digest" field) and confirmed
# against a local download on 2026-12-26. It is not a placeholder.
# The zip itself does not embed the commit hash, so the binding pin
# is tag + SHA-256; the commit is recorded above for source builds.
#
# Usage:
#   ./fetch_terrain3d.sh           download (or reuse cache) + install
#   ./fetch_terrain3d.sh --check   verify an existing install, no network
#
# Offline mirror: set TORK_TERRAIN3D_ZIP=/path/to/Terrain3D_v1.1.0-stable.zip
# to install from a local copy; the checksum is still verified.
set -eu
cd "$(dirname "$0")"

VERSION="1.1.0"
TAG="v1.1.0-stable"
COMMIT="629bbd65526bbdc3d1aa371840c7028055c30b02"
ZIP_NAME="Terrain3D_${TAG}.zip"
URL="https://github.com/TokisanGames/Terrain3D/releases/download/${TAG}/${ZIP_NAME}"
SHA256="51b78bc758f5759cbc8eaaab14e5cf4e8661717e265fdd760f5abf945f15b243"
DEST="addons/terrain_3d"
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
	if [ ! -f "$DEST/plugin.cfg" ] || [ ! -f "$DEST/terrain.gdextension" ]; then
		echo "TERRAIN3D_FETCH_CHECK_MISSING $DEST not installed; run ./fetch_terrain3d.sh" >&2
		return 1
	fi
	if ! grep -q "version=\"$VERSION\"" "$DEST/plugin.cfg"; then
		echo "TERRAIN3D_FETCH_CHECK_VERSION_MISMATCH expected $VERSION in $DEST/plugin.cfg" >&2
		return 1
	fi
	if [ ! -f "$DEST/LICENSE.txt" ]; then
		echo "TERRAIN3D_FETCH_CHECK_NO_LICENCE $DEST/LICENSE.txt missing (MIT notice must ship)" >&2
		return 1
	fi
	echo "TERRAIN3D_FETCH_CHECK_OK version=$VERSION tag=$TAG commit=$COMMIT"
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
if [ -n "${TORK_TERRAIN3D_ZIP:-}" ]; then
	ZIP="$TORK_TERRAIN3D_ZIP"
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
	echo "Refusing to install. The pin may have been re-released;" >&2
	echo "re-verify upstream before changing the checksum." >&2
	exit 1
fi
echo "sha256 verified: $SHA256"

# Extract to a temp dir and validate the layout before touching DEST.
# Honours TMPDIR; the extracted addon is ~70 MB, so point TMPDIR at a
# disk with room if /tmp is a small tmpfs. unzip runs non-interactively
# (-o, stdin closed) so a full disk fails fast instead of prompting.
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT INT TERM
unzip -q -o "$ZIP" -d "$TMP" </dev/null
for f in plugin.cfg terrain.gdextension LICENSE.txt; do
	if [ ! -f "$TMP/addons/terrain_3d/$f" ]; then
		echo "error: zip layout unexpected, addons/terrain_3d/$f missing" >&2
		exit 1
	fi
done

# Replace DEST only if it is absent, empty, or a previous Terrain3D
# install; never delete a directory that is something else.
if [ -d "$DEST" ] && [ -n "$(ls -A "$DEST")" ]; then
	if ! grep -qs 'name="Terrain3D"' "$DEST/plugin.cfg"; then
		echo "error: $DEST exists and is not a Terrain3D install; refusing to overwrite" >&2
		exit 1
	fi
	rm -rf "$DEST"
fi
mkdir -p addons
cp -R "$TMP/addons/terrain_3d" "$DEST"

check_install
echo "TERRAIN3D_FETCH_OK installed $DEST (Terrain3D $VERSION, $TAG, $COMMIT)"
echo "Next: godot --headless --import --path . && godot --headless --path . --quit-after 30"
