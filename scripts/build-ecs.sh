#!/bin/sh
# Build the Rust ECS GDExtension (release) into modules/tork_ecs/bin/.
set -eu
cd "$(dirname "$0")/../modules/tork_ecs"
export PATH="$HOME/.cargo/bin:$PATH"
cargo build --release -p tork_ecs_godot "$@"
mkdir -p bin
cp target/release/libtork_ecs_godot.so bin/libtork_ecs.so 2>/dev/null || cp target/release/libtork_ecs_godot.dylib bin/libtork_ecs.dylib 2>/dev/null || cp target/release/tork_ecs_godot.dll bin/tork_ecs.dll
ls -la bin/
