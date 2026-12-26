#!/bin/sh
# Fetch the pinned Godot upstream into upstream/ (shallow, exact commit).
set -eu
cd "$(dirname "$0")/.."
TAG=$(python3 -c "import json;print(json.load(open('upstream.json'))['tag'])")
COMMIT=$(python3 -c "import json;print(json.load(open('upstream.json'))['commit'])")
REPO=$(python3 -c "import json;print(json.load(open('upstream.json'))['repo'])")
if [ -d upstream/.git ]; then
  echo "upstream/ already present; remove it to refetch"
  exit 0
fi
git clone --depth 1 --branch "$TAG" "$REPO" upstream
HEAD=$(git -C upstream rev-parse HEAD)
if [ "$HEAD" != "$COMMIT" ]; then
  echo "ERROR: upstream HEAD $HEAD != pinned $COMMIT" >&2
  exit 1
fi
echo "upstream pinned at $TAG ($COMMIT)"
