#!/bin/sh
# Build the Rust ECS GDExtension (release) into modules/tork_ecs/bin/.
set -eu
cd "$(dirname "$0")/../modules/tork_ecs"
export PATH="$HOME/.cargo/bin:$PATH"
cargo build --release "$@"
mkdir -p bin
cp target/release/libtork_ecs.so bin/ 2>/dev/null || cp target/release/tork_ecs.dll bin/
ls -la bin/
