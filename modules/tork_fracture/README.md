# tork_fracture — destruction (own Rust implementation)

Blast-inspired concept, own code: box -> 3D Voronoi convex
chunks (bisector-plane clipping), volume/centroid per chunk,
bond graph with area-scaled strength, radial damage, connected
components as rigid bodies for Jolt. No NVIDIA code used;
Blast/Flow FFI stays a queued compile-time option.

Tests: 6 pass. Bench: `cargo run --release --example bench`.
