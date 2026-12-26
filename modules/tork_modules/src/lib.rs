//! tork_modules — modular add-on registry for TorkEngine.
//!
//! Every add-on is a module with a verified licence, an honest
//! integration status, and an integration path. Nothing is claimed
//! working until its status says Integrated with tests behind it.
//! Default physics stays Jolt (see tork_physics).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Real integration in this repo, tests passing.
    Integrated,
    /// Godot GDExtension/addon: install into project, version-pin.
    GodotAddon,
    /// Queued: licence/path recorded, code not yet integrated.
    Queued,
}

/// Two-tier module on/off (user decision 2026-12-26):
/// heavy native/GPU backends are compile-time feature flags
/// (off = not built, no binary weight); ordinary modules toggle
/// at runtime from an editor tick, no rebuild. Export ships
/// only enabled modules. See docs/module-toggles.md.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToggleTier {
    CompileTime,
    Runtime,
}

#[derive(Clone, Copy, Debug)]
pub struct Module {
    pub name: &'static str,
    pub purpose: &'static str,
    pub licence: &'static str,
    pub status: Status,
    pub integration: &'static str,
    pub tier: ToggleTier,
    pub default_enabled: bool,
}

pub mod toggle;
pub use toggle::ModuleSet;

pub const MODULES: &[Module] = &[
    Module {
        name: "meshoptimizer",
        purpose: "Mesh simplification/LOD, vertex cache optimization",
        licence: "MIT (verified)",
        status: Status::Integrated,
        integration: "Rust `meshopt` crate in this module; simplify() below",
        tier: ToggleTier::Runtime,
        default_enabled: true,
    },
    Module {
        name: "Steam Audio",
        purpose: "HRTF spatial audio, occlusion, reverb",
        licence: "Apache-2.0 (verified, v4.8.1 pin); prebuilt lib contains Intel IPP proprietary — build from source IPP-off, never default",
        status: Status::Integrated,
        integration: "modules/tork_audio_spatial: pure-Rust spatial fallback (11 tests) + steam-audio FFI feature (type-checked; native IPP-off build in .github/workflows/steam-audio.yml, first dispatch pending)",
        tier: ToggleTier::CompileTime,
        default_enabled: false,
    },
    Module {
        name: "ozz-animation",
        purpose: "Skeletal animation runtime",
        licence: "MIT (verified, 0.17.0 pin)",
        status: Status::Integrated,
        integration: "modules/tork_anim: pure-Rust sampling/blend/IK (9 tests) + ozz FFI shim feature, native runtime built+run in smoke",
        tier: ToggleTier::CompileTime,
        default_enabled: false,
    },
    Module {
        name: "NVIDIA Blast",
        purpose: "Destruction/fracture",
        licence: "Own implementation (Blast concept only; no NVIDIA code)",
        status: Status::Integrated,
        integration: "modules/tork_fracture: Voronoi convex chunks, bond graph, radial damage, components as Jolt bodies (6 tests)",
        tier: ToggleTier::Runtime,
        default_enabled: true,
    },
    Module {
        name: "NVIDIA Flow",
        purpose: "GPU fluid/smoke simulation",
        licence: "Own implementation (Flow proprietary; never default, licence review before any upstream use)",
        status: Status::Integrated,
        integration: "modules/tork_flow: grid fluid/smoke CPU reference, advection/buoyancy/projection (9 tests); GPU port queued",
        tier: ToggleTier::CompileTime,
        default_enabled: false,
    },
    Module {
        name: "LimboAI",
        purpose: "Behavior trees + state machines for Godot",
        licence: "MIT (verified)",
        status: Status::GodotAddon,
        integration: "GDExtension addon, supports Godot 4.8; pin release",
        tier: ToggleTier::CompileTime,
        default_enabled: false,
    },
    Module {
        name: "RVO2",
        purpose: "Crowd navigation / ORCA avoidance",
        licence: "Own ORCA implementation (RVO2 Apache-2.0, verify-from-source pending)",
        status: Status::Integrated,
        integration: "modules/tork_crowd; agents as tork_ecs entities",
        tier: ToggleTier::Runtime,
        default_enabled: true,
    },
    Module {
        name: "Tracy Profiler",
        purpose: "Frame/CPU profiling",
        licence: "BSD-3-Clause (verified)",
        status: Status::Integrated,
        integration: "modules/tork_profile own profiler + optional tracy feature (tracy-client); never in shipping builds",
        tier: ToggleTier::CompileTime,
        default_enabled: false,
    },
    Module {
        name: "GameNetworkingSockets",
        purpose: "UDP networking, relay, encryption (Valve)",
        licence: "Own implementation (GNS concept only; no Valve code)",
        status: Status::Integrated,
        integration: "modules/tork_net: reliable/unreliable UDP channels, fragmentation, ack/retransmit, congestion window, loss-sim tests (34 tests)",
        tier: ToggleTier::Runtime,
        default_enabled: true,
    },
    Module {
        name: "WaveFunctionCollapse",
        purpose: "Constraint-based procedural tiling/levels",
        licence: "MIT (verified; sample tilesets NOT included)",
        status: Status::Integrated,
        integration: "Own Rust solver in modules/tork_procgen",
        tier: ToggleTier::Runtime,
        default_enabled: true,
    },
    Module {
        name: "FastNoiseLite",
        purpose: "Procedural noise (terrain, clouds, textures)",
        licence: "MIT (verified)",
        status: Status::Integrated,
        integration: "Own fractal noise in modules/tork_procgen",
        tier: ToggleTier::Runtime,
        default_enabled: true,
    },
    Module {
        name: "Learned Motion Matching",
        purpose: "Neural motion matching animation (Ubisoft La Forge)",
        licence: "Own implementation (PCA-learned projection; no LAFAN1 data)",
        status: Status::Integrated,
        integration: "modules/tork_motion: motion database, KD-tree search, inertialisation (8 tests)",
        tier: ToggleTier::CompileTime,
        default_enabled: false,
    },
    Module {
        name: "Basis Universal",
        purpose: "GPU texture supercompression (KTX2/.basis)",
        licence: "Apache-2.0 (verified, Binomial LLC; ship NOTICE)",
        status: Status::Integrated,
        integration: "modules/tork_basis: KTX2 parse/write+validate, ETC1S/UASTC detection, transcode target ladder, atlas packers, mip-streaming hints (14 tests); native Basis codec FFI queued behind basis-ffi feature",
        tier: ToggleTier::CompileTime,
        default_enabled: false,
    },
    Module {
        name: "LZ4",
        purpose: "Fast compression for saves/assets/network",
        licence: "BSD-2-Clause for lib (verified)",
        status: Status::Integrated,
        integration: "Rust lz4_flex crate; compress()/decompress() below",
        tier: ToggleTier::Runtime,
        default_enabled: true,
    },
    Module {
        name: "FFT Ocean",
        purpose: "Tessendorf wave ocean simulation",
        licence: "Algorithm from Tessendorf paper; own implementation",
        status: Status::Integrated,
        integration: "modules/tork_ocean CPU reference; GPU compute queued",
        tier: ToggleTier::Runtime,
        default_enabled: true,
    },
    Module {
        name: "enkiTS",
        purpose: "Task scheduler for parallel jobs",
        licence: "zlib (verified, Doug Binks); own implementation, ideas only",
        status: Status::Integrated,
        integration: "modules/tork_tasks: work-stealing scheduler, task graph, pinned tasks (13 tests)",
        tier: ToggleTier::Runtime,
        default_enabled: true,
    },
    Module {
        name: "Brixelizer",
        purpose: "Sparse distance fields + dynamic GI (AMD FidelityFX)",
        licence: "Own implementation (FidelityFX MIT verified; no AMD code)",
        status: Status::Integrated,
        integration: "modules/tork_gi: sparse 8^3 SDF bricks, sphere tracing, AO (10 tests shared with cascades); GPU port queued",
        tier: ToggleTier::CompileTime,
        default_enabled: false,
    },
    Module {
        name: "Radiance Cascades",
        purpose: "Real-time GI (2D/3D radiance cascades)",
        licence: "Own implementation of published algorithm",
        status: Status::Integrated,
        integration: "modules/tork_gi: 2D radiance cascades, interval merging (10 tests shared with bricks); 3D/GPU queued",
        tier: ToggleTier::CompileTime,
        default_enabled: false,
    },
    Module {
        name: "FidelityFX FSR 3.1",
        purpose: "Temporal upscaling + frame generation (AMD)",
        licence: "MIT (verified, FidelityFX SDK; Vulkan backend in 1.1.x)",
        status: Status::Integrated,
        integration: "modules/tork_upscale (quality modes, dynamic resolution, jitter, params, pass descriptor; 16 tests) + examples/fsr_compositor CompositorEffect pass; AMD SDK dispatch + GPU run verification queued",
        tier: ToggleTier::CompileTime,
        default_enabled: false,
    },
    Module {
        name: "Intel XeSS",
        purpose: "AI upscaling (Intel)",
        licence: "Intel Simplified Software License (verified); binary redistributable unmodified, not open source",
        status: Status::Queued,
        integration: "Godot Vulkan RenderingDevice custom compositor pass; ship Intel notices",
        tier: ToggleTier::CompileTime,
        default_enabled: false,
    },
    Module {
        name: "SPlisHSPlasH",
        purpose: "SPH fluid simulation (2D/3D)",
        licence: "Own implementation (PBF equations, Macklin & Mueller 2013; SPlisHSPlasH MIT concept)",
        status: Status::Integrated,
        integration: "modules/tork_fluid: spatial-hash PBF fluid, boundary box, emitters, deterministic (8 tests)",
        tier: ToggleTier::Runtime,
        default_enabled: true,
    },
    Module {
        name: "NVIDIA FleX / PBF",
        purpose: "Position-based fluids/soft bodies",
        licence: "FleX proprietary EULA — never default; own PBF shipped",
        status: Status::Integrated,
        integration: "modules/tork_fluid own PBF solver; FleX binary not used",
        tier: ToggleTier::Runtime,
        default_enabled: false,
    },
    Module {
        name: "FFT Ocean Compute",
        purpose: "GPU FFT ocean (custom compute shader)",
        licence: "Own implementation (Tessendorf algorithm)",
        status: Status::Queued,
        integration: "Godot RenderingDevice compute; CPU reference in tork_ocean",
        tier: ToggleTier::CompileTime,
        default_enabled: false,
    },
    Module {
        name: "XPBD Solver",
        purpose: "Rope/cable/chain/flag/soft-body (own XPBD implementation)",
        licence: "Own implementation (Macklin et al. papers)",
        status: Status::Integrated,
        integration: "modules/tork_xpbd; CPU solver, GPU port queued",
        tier: ToggleTier::Runtime,
        default_enabled: true,
    },
    Module {
        name: "Runtime Virtual Texturing / Deformation",
        purpose: "Mud/snow tracks, bullet holes, runtime heightmap/texture deformation",
        licence: "Own implementation",
        status: Status::Integrated,
        integration: "modules/tork_deform CPU reference + GLSL compute stamp; GPU verification queued",
        tier: ToggleTier::Runtime,
        default_enabled: true,
    },
    Module {
        name: "Ink (Inkle)",
        purpose: "Branching narrative scripting",
        licence: "MIT (verified, inkle/ink)",
        status: Status::Integrated,
        integration: "modules/tork_narrative Rust runtime for inklecate story JSON (subset; see README limits)",
        tier: ToggleTier::Runtime,
        default_enabled: true,
    },
    Module {
        name: "Yarn Spinner",
        purpose: "Dialogue scripting (screenplay-like, line IDs for localisation)",
        licence: "MIT (verified, YarnSpinnerTool/YarnSpinner; Rust port Apache-2.0)",
        status: Status::GodotAddon,
        integration: "YarnSpinner-Godot addon (MIT) or YarnSpinner-Rust crate; pin version before use",
        tier: ToggleTier::CompileTime,
        default_enabled: false,
    },
    Module {
        name: "Pure Data (libpd)",
        purpose: "Embeddable Pd patch synthesis (procedural audio)",
        licence: "BSD-3-Clause (verified); own synth shipped, libpd FFI queued",
        status: Status::Integrated,
        integration: "modules/tork_synth own Rust synth (7 tests); libpd patch FFI still queued compile-time",
        tier: ToggleTier::Runtime,
        default_enabled: true,
    },
    Module {
        name: "SoLoud",
        purpose: "Procedural synth + lightweight game audio engine",
        licence: "zlib/libpng (verified); own synth shipped, SoLoud FFI queued",
        status: Status::Integrated,
        integration: "modules/tork_synth: oscillators/ADSR/biquad/delay voice pool (7 tests)",
        tier: ToggleTier::Runtime,
        default_enabled: true,
    },
    Module {
        name: "Terrain3D",
        purpose: "Clipmap terrain editor + runtime for Godot",
        licence: "MIT (verified, v1.1.0-stable pin 629bbd6)",
        status: Status::GodotAddon,
        integration: "GDExtension addon; examples/terrain3d_smoke verified TERRAIN3D_SMOKE_OK on Godot 4.8 headless",
        tier: ToggleTier::CompileTime,
        default_enabled: false,
    },
    Module {
        name: "FFI Batch Bridge",
        purpose: "Batched C/C++ FFI: one crossing per system batch, generational handles",
        licence: "Own implementation",
        status: Status::Integrated,
        integration: "modules/tork_bridge; C ABI + header include/tork_bridge.h",
        tier: ToggleTier::Runtime,
        default_enabled: true,
    },
    Module {
        name: "zstd",
        purpose: "High-ratio compression for packs/saves (complements LZ4)",
        licence: "BSD-3-Clause (zstd C library); crate MIT/Apache-2.0",
        status: Status::Integrated,
        integration: "modules/tork_compress unified zstd+LZ4 API + save-pack container",
        tier: ToggleTier::Runtime,
        default_enabled: true,
    },
    Module {
        name: "FlatBuffers Serialisation",
        purpose: "Zero-copy save/replication format (entity state), verified on load",
        licence: "Apache-2.0 (verified); Cap'n Proto MIT evaluated, kept behind capnp-eval feature",
        status: Status::Integrated,
        integration: "modules/tork_serial; bench in README (capnp faster, FlatBuffers shipped for verifier/API stability)",
        tier: ToggleTier::Runtime,
        default_enabled: true,
    },
    Module {
        name: "Assimp Import",
        purpose: "Model import: native OBJ/glTF core, Assimp FFI for 40+ formats",
        licence: "BSD-3-Clause (verified, v6.0.6 pin); native core own implementation",
        status: Status::Integrated,
        integration: "modules/tork_import; Assimp behind cargo feature `assimp` (compile-time), native core runtime",
        tier: ToggleTier::Runtime,
        default_enabled: true,
    },
    Module {
        name: "Detour TileCache",
        purpose: "Dynamic navmesh tiles: live pathfinding updates when players build",
        licence: "Own implementation (Recast/Detour zlib expected; verify before vendoring any code)",
        status: Status::Integrated,
        integration: "modules/tork_nav: tiled grid navmesh, budgeted tile rebuild, A*, crowd hook (10 tests)",
        tier: ToggleTier::Runtime,
        default_enabled: true,
    },
    Module {
        name: "Tork Editor Plugin",
        purpose: "Editor customisation: module panel, ECS inspector, Tork theme/logo",
        licence: "Own implementation",
        status: Status::Integrated,
        integration: "editor/tork_editor_plugin Godot plugin; two-tier module ticks, ECS snapshot inspector (31/31 harness)",
        tier: ToggleTier::Runtime,
        default_enabled: true,
    },
    Module {
        name: "In-Editor Modeling (Manifold-style)",
        purpose: "CSG/Boolean level blockout, primitives, extrusion, lathe",
        licence: "Own implementation (Manifold Apache-2.0 verified; FFI queued)",
        status: Status::Integrated,
        integration: "modules/tork_modeling: SDF booleans + marching-tetrahedra extraction (8 tests)",
        tier: ToggleTier::Runtime,
        default_enabled: true,
    },
    Module {
        name: "PCG Graph",
        purpose: "Node-based procedural scatter: noise, masks, splines, filters",
        licence: "Own implementation",
        status: Status::Integrated,
        integration: "modules/tork_pcg: DAG evaluation, deterministic scatter (10 tests); editor graph UI queued",
        tier: ToggleTier::Runtime,
        default_enabled: true,
    },
    Module {
        name: "Cinematic Sequencer",
        purpose: "Multi-track timeline: camera cuts, transforms, audio/event cues",
        licence: "Own implementation",
        status: Status::Integrated,
        integration: "modules/tork_sequencer (10 tests); editor timeline UI queued",
        tier: ToggleTier::Runtime,
        default_enabled: true,
    },
    Module {
        name: "Camera Rig",
        purpose: "Spring-arm camera, collision shortening, trauma shake, FOV kick",
        licence: "Own implementation",
        status: Status::Integrated,
        integration: "modules/tork_camera (8 tests)",
        tier: ToggleTier::Runtime,
        default_enabled: true,
    },
    Module {
        name: "IK Retargeting",
        purpose: "Animation retargeting across proportions, FABRIK + two-bone IK",
        licence: "Own implementation",
        status: Status::Integrated,
        integration: "modules/tork_retarget (9 tests) over tork_anim pipeline",
        tier: ToggleTier::Runtime,
        default_enabled: true,
    },
    Module {
        name: "PSO Cache / Shader Pre-warming",
        purpose: "Pipeline-state cache + budgeted pre-warm, zero shader stutter",
        licence: "Own implementation",
        status: Status::Integrated,
        integration: "modules/tork_pso (16 tests); RenderingDevice wiring queued",
        tier: ToggleTier::Runtime,
        default_enabled: true,
    },
    Module {
        name: "Async Texture Streaming",
        purpose: "Camera-distance mip residency under VRAM budget",
        licence: "Own implementation",
        status: Status::Integrated,
        integration: "modules/tork_texstream (14 tests) over tork_basis; IO/GPU wiring queued",
        tier: ToggleTier::Runtime,
        default_enabled: true,
    },
    Module {
        name: "Material Parameter Collection",
        purpose: "Global shader parameters: weather, wind, wetness for all materials",
        licence: "Own implementation",
        status: Status::Integrated,
        integration: "modules/tork_material (13 tests), std140 packing, weather presets",
        tier: ToggleTier::Runtime,
        default_enabled: true,
    },
];

pub fn find(name: &str) -> Option<&'static Module> {
    MODULES.iter().find(|m| m.name.eq_ignore_ascii_case(name))
}

/// meshoptimizer integration: simplify an indexed triangle mesh.
/// Returns simplified indices. `target_ratio` 0.0–1.0 of index count.
pub fn simplify_mesh(
    indices: &[u32],
    positions: &[[f32; 3]],
    target_ratio: f32,
    target_error: f32,
) -> Vec<u32> {
    let target_count = ((indices.len() as f32 * target_ratio) as usize / 3) * 3;
    let vertex_positions: Vec<u8> = positions
        .iter()
        .flat_map(|p| p.iter().flat_map(|v| v.to_ne_bytes()))
        .collect();
    let adapter = meshopt::VertexDataAdapter::new(&vertex_positions, 12, 0)
        .expect("position adapter");
    meshopt::simplify(
        indices,
        &adapter,
        target_count.max(3),
        target_error,
        meshopt::SimplifyOptions::None,
        None,
    )
}


/// LZ4 block compression (lz4_flex, pure Rust).
pub fn compress(data: &[u8]) -> Vec<u8> {
    lz4_flex::compress_prepend_size(data)
}
pub fn decompress(data: &[u8]) -> Option<Vec<u8>> {
    lz4_flex::decompress_size_prepended(data).ok()
}
