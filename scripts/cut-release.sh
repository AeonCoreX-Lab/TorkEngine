#!/usr/bin/env bash
# Cut a TorkEngine release.
#
# Usage: scripts/cut-release.sh X.Y.Z [--dry-run]
#
# What it does, in order:
#   1. Preflight: clean tree, on main, version is a plain X.Y.Z,
#      tag vX.Y.Z does not exist yet, [Unreleased] has content.
#   2. Moves CHANGELOG [Unreleased] entries under "## [X.Y.Z] - <today>",
#      writes X.Y.Z into VERSION, commits as "Release vX.Y.Z".
#   3. Runs scripts/pre-tag-audit.sh X.Y.Z.
#   4. Tags vX.Y.Z and pushes main + the tag. The tag triggers
#      .github/workflows/release.yml, which publishes the GitHub Release
#      with the changelog section as its body.
#   5. Bumps VERSION to the next patch -dev and commits that, so main
#      never claims to be the released version after publishing.
#
# A public release is a maintainer decision: this script is only run
# deliberately, never from CI.
set -eu
cd "$(dirname "$0")/.."

version="${1:-}"
dry=0
[ "${2:-}" = "--dry-run" ] && dry=1

case "$version" in
  [0-9]*.[0-9]*.[0-9]*) ;;
  *) echo "usage: $0 X.Y.Z [--dry-run]" >&2; exit 2 ;;
esac
case "$version" in
  *-*) echo "refusing pre-release/dev version '$version'" >&2; exit 2 ;;
esac
tag="v$version"

branch="$(git rev-parse --abbrev-ref HEAD)"
[ "$branch" = "main" ] || { echo "must be on main (on $branch)" >&2; exit 1; }
[ -z "$(git status --porcelain)" ] || { echo "working tree not clean" >&2; exit 1; }
if git rev-parse "$tag" >/dev/null 2>&1; then
  echo "tag $tag already exists" >&2; exit 1
fi
grep -q '^## \[Unreleased\]' CHANGELOG.md || {
  echo "CHANGELOG.md has no [Unreleased] section" >&2; exit 1; }

today="$(date +%F)"
next="$(printf '%s' "$version" | awk -F. '{printf "%d.%d.%d-dev", $1, $2, $3 + 1}')"

if [ "$dry" = 1 ]; then
  echo "dry run: would release $tag on $today, then bump VERSION to $next"
  exit 0
fi

# Move Unreleased content under the new version heading, keeping a fresh
# empty [Unreleased] section on top.
python3 - "$version" "$today" <<'PY'
import re, sys
version, today = sys.argv[1], sys.argv[2]
text = open("CHANGELOG.md").read()
heading = f"## [Unreleased]\n\n## [{version}] - {today}\n"
new, count = re.subn(r"^## \[Unreleased\]\n", heading, text, count=1, flags=re.M)
if count != 1:
    sys.exit("could not rewrite CHANGELOG.md")
open("CHANGELOG.md", "w").write(new)
PY
printf '%s\n' "$version" > VERSION

if ! bash scripts/pre-tag-audit.sh "$version"; then
  git checkout -- CHANGELOG.md VERSION
  echo "audit failed; CHANGELOG.md and VERSION restored, nothing tagged" >&2
  exit 1
fi

git add CHANGELOG.md VERSION
git commit -m "Release $tag"
git tag -a "$tag" -m "TorkEngine $tag"
git push origin main "$tag"

printf '%s\n' "$next" > VERSION
git add VERSION
git commit -m "Bump VERSION to $next"
git push origin main

echo "released $tag; main now at $next"
echo "release workflow: https://github.com/AeonCoreX-Lab/TorkEngine/actions"
