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

#[derive(Clone, Copy, Debug)]
pub struct Module {
    pub name: &'static str,
    pub purpose: &'static str,
    pub licence: &'static str,
    pub status: Status,
    pub integration: &'static str,
}

pub const MODULES: &[Module] = &[
    Module {
        name: "meshoptimizer",
        purpose: "Mesh simplification/LOD, vertex cache optimization",
        licence: "MIT (verified)",
        status: Status::Integrated,
        integration: "Rust `meshopt` crate in this module; simplify() below",
    },
    Module {
        name: "Steam Audio",
        purpose: "HRTF spatial audio, occlusion, reverb",
        licence: "Apache-2.0 (verified); prebuilt lib contains Intel IPP proprietary — build from source or ship notices",
        status: Status::Queued,
        integration: "C API FFI crate + Godot AudioServer bus effect",
    },
    Module {
        name: "ozz-animation",
        purpose: "Skeletal animation runtime",
        licence: "to verify from source before use",
        status: Status::Queued,
        integration: "C++ FFI or Rust port evaluation; feeds tork_ecs transforms",
    },
    Module {
        name: "NVIDIA Blast",
        purpose: "Destruction/fracture",
        licence: "BSD-3 historically in PhysX repo; pin version, verify",
        status: Status::Queued,
        integration: "C++ FFI with PhysX/Jolt bodies",
    },
    Module {
        name: "NVIDIA Flow",
        purpose: "GPU fluid/smoke simulation",
        licence: "BSD-3 historically in PhysX repo; pin version, verify",
        status: Status::Queued,
        integration: "GPU compute; PC-level first (mobile later)",
    },
    Module {
        name: "LimboAI",
        purpose: "Behavior trees + state machines for Godot",
        licence: "MIT (verified)",
        status: Status::GodotAddon,
        integration: "GDExtension addon, supports Godot 4.8; pin release",
    },
    Module {
        name: "RVO2",
        purpose: "Crowd navigation / ORCA avoidance",
        licence: "Own ORCA implementation (RVO2 Apache-2.0, verify-from-source pending)",
        status: Status::Integrated,
        integration: "modules/tork_crowd; agents as tork_ecs entities",
    },
    Module {
        name: "Tracy Profiler",
        purpose: "Frame/CPU profiling",
        licence: "BSD-3-Clause (verified)",
        status: Status::Integrated,
        integration: "modules/tork_profile own profiler + optional tracy feature (tracy-client); never in shipping builds",
    },
    Module {
        name: "GameNetworkingSockets",
        purpose: "UDP networking, relay, encryption (Valve)",
        licence: "to verify from source before use",
        status: Status::Queued,
        integration: "C API FFI crate; replication layer over tork_ecs",
    },
    Module {
        name: "WaveFunctionCollapse",
        purpose: "Constraint-based procedural tiling/levels",
        licence: "MIT (verified; sample tilesets NOT included)",
        status: Status::Integrated,
        integration: "Own Rust solver in modules/tork_procgen",
    },
    Module {
        name: "FastNoiseLite",
        purpose: "Procedural noise (terrain, clouds, textures)",
        licence: "MIT (verified)",
        status: Status::Integrated,
        integration: "Own fractal noise in modules/tork_procgen",
    },
    Module {
        name: "Learned Motion Matching",
        purpose: "Neural motion matching animation (Ubisoft La Forge)",
        licence: "Code MIT (orangeduck reference, verified); LAFAN1 dataset CC BY-NC-ND — NOT for commercial use",
        status: Status::Queued,
        integration: "Motion database search first; learned nets need own mocap data",
    },
    Module {
        name: "Basis Universal",
        purpose: "GPU texture supercompression (KTX2/.basis)",
        licence: "Apache-2.0 (verified, Binomial LLC; ship NOTICE)",
        status: Status::Queued,
        integration: "Encoder in asset pipeline, transcoder at load; basis-universal Rust bindings exist",
    },
    Module {
        name: "LZ4",
        purpose: "Fast compression for saves/assets/network",
        licence: "BSD-2-Clause for lib (verified)",
        status: Status::Integrated,
        integration: "Rust lz4_flex crate; compress()/decompress() below",
    },
    Module {
        name: "FFT Ocean",
        purpose: "Tessendorf wave ocean simulation",
        licence: "Algorithm from Tessendorf paper; own implementation",
        status: Status::Integrated,
        integration: "modules/tork_ocean CPU reference; GPU compute queued",
    },
    Module {
        name: "enkiTS",
        purpose: "Task scheduler for parallel jobs",
        licence: "zlib (verified, Doug Binks)",
        status: Status::Queued,
        integration: "C API FFI for C++ side; Rust side uses rayon today",
    },
    Module {
        name: "Brixelizer",
        purpose: "Sparse distance fields + dynamic GI (AMD FidelityFX)",
        licence: "MIT (verified, AMD FidelityFX SDK)",
        status: Status::Queued,
        integration: "Vulkan compute shaders in renderer; PC-level first",
    },
    Module {
        name: "Radiance Cascades",
        purpose: "Real-time GI (2D/3D radiance cascades)",
        licence: "Algorithm/paper; own implementation, verify any reference code licence before use",
        status: Status::Queued,
        integration: "Compute shader cascades over SDF (pairs with Brixelizer)",
    },
    Module {
        name: "FidelityFX FSR 3.1",
        purpose: "Temporal upscaling + frame generation (AMD)",
        licence: "MIT (verified, FidelityFX SDK; Vulkan backend in 1.1.x)",
        status: Status::Queued,
        integration: "Godot Vulkan RenderingDevice custom compositor pass (CompositorEffect)",
    },
    Module {
        name: "Intel XeSS",
        purpose: "AI upscaling (Intel)",
        licence: "Intel Simplified Software License (verified); binary redistributable unmodified, not open source",
        status: Status::Queued,
        integration: "Godot Vulkan RenderingDevice custom compositor pass; ship Intel notices",
    },
    Module {
        name: "SPlisHSPlasH",
        purpose: "SPH fluid simulation (2D/3D)",
        licence: "MIT (verified; extern deps separate)",
        status: Status::Queued,
        integration: "C++ FFI; particles into tork_ecs/rendering",
    },
    Module {
        name: "NVIDIA FleX / PBF",
        purpose: "Position-based fluids/soft bodies",
        licence: "FleX proprietary EULA to verify; PBF algorithm own implementation path",
        status: Status::Queued,
        integration: "Own PBF compute solver preferred over FleX binary",
    },
    Module {
        name: "FFT Ocean Compute",
        purpose: "GPU FFT ocean (custom compute shader)",
        licence: "Own implementation (Tessendorf algorithm)",
        status: Status::Queued,
        integration: "Godot RenderingDevice compute; CPU reference in tork_ocean",
    },
    Module {
        name: "XPBD Solver",
        purpose: "Rope/cable/chain/flag/soft-body (own XPBD implementation)",
        licence: "Own implementation (Macklin et al. papers)",
        status: Status::Integrated,
        integration: "modules/tork_xpbd; CPU solver, GPU port queued",
    },
    Module {
        name: "Runtime Virtual Texturing / Deformation",
        purpose: "Mud/snow tracks, bullet holes, runtime heightmap/texture deformation",
        licence: "Own implementation",
        status: Status::Integrated,
        integration: "modules/tork_deform CPU reference + GLSL compute stamp; GPU verification queued",
    },
    Module {
        name: "Ink (Inkle)",
        purpose: "Branching narrative scripting",
        licence: "MIT (verified, inkle/ink)",
        status: Status::Integrated,
        integration: "modules/tork_narrative Rust runtime for inklecate story JSON (subset; see README limits)",
    },
    Module {
        name: "Yarn Spinner",
        purpose: "Dialogue scripting (screenplay-like, line IDs for localisation)",
        licence: "MIT (verified, YarnSpinnerTool/YarnSpinner; Rust port Apache-2.0)",
        status: Status::GodotAddon,
        integration: "YarnSpinner-Godot addon (MIT) or YarnSpinner-Rust crate; pin version before use",
    },
    Module {
        name: "Pure Data (libpd)",
        purpose: "Embeddable Pd patch synthesis (procedural audio)",
        licence: "BSD-3-Clause (verified, libpd/pure-data)",
        status: Status::Queued,
        integration: "C FFI via libpd-rs; patches feed Godot AudioStreamGenerator; single global instance limit",
    },
    Module {
        name: "SoLoud",
        purpose: "Procedural synth + lightweight game audio engine",
        licence: "zlib/libpng (verified, jarikomppa/soloud; bundled libs vary, all liberal)",
        status: Status::Queued,
        integration: "C API FFI (soloud-sys exists); synth voices mixed into Godot audio bus",
    },
    Module {
        name: "Terrain3D",
        purpose: "Clipmap terrain editor + runtime for Godot",
        licence: "MIT (verified)",
        status: Status::GodotAddon,
        integration: "GDExtension addon; check 4.8 build before pinning",
    },
    Module {
        name: "FFI Batch Bridge",
        purpose: "Batched C/C++ FFI: one crossing per system batch, generational handles",
        licence: "Own implementation",
        status: Status::Integrated,
        integration: "modules/tork_bridge; C ABI + header include/tork_bridge.h",
    },
    Module {
        name: "zstd",
        purpose: "High-ratio compression for packs/saves (complements LZ4)",
        licence: "BSD-3-Clause (zstd C library); crate MIT/Apache-2.0",
        status: Status::Integrated,
        integration: "modules/tork_compress unified zstd+LZ4 API + save-pack container",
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
