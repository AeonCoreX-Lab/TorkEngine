#!/bin/sh
# Install the tork_ecs module into a game project as addons/tork_ecs.
# Usage: scripts/install-ecs.sh /path/to/game-project
set -eu
cd "$(dirname "$0")/.."
DEST=${1:?usage: install-ecs.sh /path/to/game-project}
mkdir -p "$DEST/addons"
rm -rf "$DEST/addons/tork_ecs"
cp -R modules/tork_ecs "$DEST/addons/tork_ecs"
echo "tork_ecs installed -> $DEST/addons/tork_ecs"
