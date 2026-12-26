#!/bin/sh
# Fetch the pinned LimboAI addon into this smoke project.
#
# LimboAI is NOT vendored in the TorkEngine repo. This script
# downloads the official upstream GDExtension release zip, verifies
# its SHA-256, and installs addons/limboai/ next to this script
# (git-ignored via examples/*/addons/).
#
# Pin (verified 2026-12-26 against the upstream repo + releases API):
#   repo    https://github.com/limbonaut/limboai
#   tag     v1.9.0 (published 2026-12-12)
#   commit  65dc1ac65c48bc7f283e3891a579eccbd1b4c209
#   licence MIT (LICENSE.md ships inside the addon; keep it.
#           LOGO_LICENSE.md covers the logo separately)
#   Godot   1.9.x requires Godot 4.8+ (upstream compatibility
#           table; the .gdextension sets compatibility_minimum
#           = "4.8"). TorkEngine pins Godot 4.8, so this is the
#           first LimboAI line usable on our pin. The 1.8.x line
#           targets Godot 4.6/4.7 and breaks on 4.8's dock system.
#
# The SHA-256 below is the digest published by the GitHub releases
# API for limboai+v1.9.0.gdextension-4.8.zip, confirmed against a
# local download on 2026-12-26. The zip does not embed the commit
# hash, so the binding pin is tag + SHA-256; the commit is recorded
# above for anyone building LimboAI from source instead (module
# build, which is also the C# route — the GDExtension exposes
# GDScript only).
#
# Usage:
#   ./fetch_limboai.sh           download (or reuse cache) + install
#   ./fetch_limboai.sh --check   verify an existing install, no network
#
# Offline mirror: set TORK_LIMBOAI_ZIP=/path/to/zip to install from
# a local copy; the checksum is still verified.
set -eu
cd "$(dirname "$0")"

VERSION="1.9.0"
TAG="v1.9.0"
COMMIT="65dc1ac65c48bc7f283e3891a579eccbd1b4c209"
ZIP_NAME="limboai+${TAG}.gdextension-4.8.zip"
URL="https://github.com/limbonaut/limboai/releases/download/${TAG}/limboai%2B${TAG}.gdextension-4.8.zip"
SHA256="c518d61e2d9e4e8a1224eb2f92181af6ad3f4f407948db5b584e9c1cc435da53"
DEST="addons/limboai"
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
	if [ ! -f "$DEST/version.txt" ] || [ ! -f "$DEST/bin/limboai.gdextension" ]; then
		echo "LIMBOAI_FETCH_CHECK_MISSING $DEST not installed; run ./fetch_limboai.sh" >&2
		return 1
	fi
	if [ "$(cat "$DEST/version.txt")" != "v$VERSION" ]; then
		echo "LIMBOAI_FETCH_CHECK_VERSION_MISMATCH expected v$VERSION in $DEST/version.txt" >&2
		return 1
	fi
	if ! grep -q 'compatibility_minimum = "4.8"' "$DEST/bin/limboai.gdextension"; then
		echo "LIMBOAI_FETCH_CHECK_COMPATIBILITY $DEST/bin/limboai.gdextension does not declare Godot 4.8" >&2
		return 1
	fi
	if [ ! -f "$DEST/LICENSE.md" ]; then
		echo "LIMBOAI_FETCH_CHECK_NO_LICENCE $DEST/LICENSE.md missing (MIT notice must ship)" >&2
		return 1
	fi
	echo "LIMBOAI_FETCH_CHECK_OK version=$VERSION tag=$TAG commit=$COMMIT"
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
if [ -n "${TORK_LIMBOAI_ZIP:-}" ]; then
	ZIP="$TORK_LIMBOAI_ZIP"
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
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT INT TERM
unzip -q -o "$ZIP" -d "$TMP" </dev/null
for f in version.txt bin/limboai.gdextension LICENSE.md; do
	if [ ! -f "$TMP/addons/limboai/$f" ]; then
		echo "error: zip layout unexpected, addons/limboai/$f missing" >&2
		exit 1
	fi
done

# Replace DEST only if it is absent, empty, or a previous LimboAI
# install; never delete a directory that is something else.
if [ -d "$DEST" ] && [ -n "$(ls -A "$DEST")" ]; then
	if [ ! -f "$DEST/version.txt" ] || [ ! -f "$DEST/bin/limboai.gdextension" ]; then
		echo "error: $DEST exists and is not a LimboAI install; refusing to overwrite" >&2
		exit 1
	fi
	rm -rf "$DEST"
fi
mkdir -p addons
cp -R "$TMP/addons/limboai" "$DEST"

check_install
echo "LIMBOAI_FETCH_OK installed $DEST (LimboAI $VERSION, $TAG, $COMMIT)"
echo "Next: godot --headless --import --path . && godot --headless --path . --quit-after 60"
