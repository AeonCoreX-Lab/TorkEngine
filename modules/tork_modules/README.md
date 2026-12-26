# tork_modules — modular add-on registry (Rust)

Ten add-on modules with verified licence, honest status, and
integration path (`src/lib.rs` MODULES table, tested). Default
physics stays Jolt.

- **Integrated now:** meshoptimizer (MIT, mesh simplification
  tested), LZ4 (BSD-2, lz4_flex roundtrip tested),
  WaveFunctionCollapse + FastNoiseLite-style noise (own Rust in
  `tork_procgen`, MIT references, no samples shipped).
- **Godot addons (pin release, install into project):** LimboAI
  (MIT, behavior trees/state machines, Godot 4.8), Terrain3D (MIT,
  clipmap terrain; verify 4.8 build before pinning).
- **Queued with path recorded:** Steam Audio (Apache-2.0; prebuilt
  contains Intel IPP proprietary — build from source or ship
  notices), ozz-animation, NVIDIA Blast, NVIDIA Flow (BSD-3
  historically in PhysX repo — pin + verify), RVO2, Tracy Profiler
  (BSD-3, dev builds only), GameNetworkingSockets.
  Licences marked "to verify" must be read from source before code use.
