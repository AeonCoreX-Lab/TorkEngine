#!/bin/sh
# Install the Rust tork_ecs GDExtension into a game project.
# Usage: scripts/install-ecs.sh /path/to/game-project
# Run scripts/build-ecs.sh first so bin/ contains the library.
set -eu
cd "$(dirname "$0")/.."
DEST=${1:?usage: install-ecs.sh /path/to/game-project}
mkdir -p "$DEST/addons/tork_ecs/bin"
cp modules/tork_ecs/tork_ecs.gdextension "$DEST/addons/tork_ecs/"
cp modules/tork_ecs/bin/* "$DEST/addons/tork_ecs/bin/"
echo "tork_ecs (Rust) installed -> $DEST/addons/tork_ecs"
