use tork_modules::{find, simplify_mesh, Status, MODULES};

#[test]
fn registry_complete_and_honest() {
    assert_eq!(MODULES.len(), 93);
    for name in ["Steam Audio", "ozz-animation", "NVIDIA Blast", "NVIDIA Flow",
                 "LimboAI", "RVO2", "meshoptimizer", "Tracy Profiler",
                 "GameNetworkingSockets", "Terrain3D", "WaveFunctionCollapse",
                 "FastNoiseLite", "Learned Motion Matching", "Basis Universal", "LZ4",
                 "FFT Ocean", "enkiTS", "Brixelizer", "Radiance Cascades",
                 "FidelityFX FSR 3.1", "Intel XeSS", "SPlisHSPlasH",
                 "NVIDIA FleX / PBF", "FFT Ocean Compute", "XPBD Solver",
                 "Runtime Virtual Texturing / Deformation", "Ink (Inkle)",
                 "Yarn Spinner", "Pure Data (libpd)", "SoLoud", "FluidSynth SoundFont", "FFI Batch Bridge", "zstd", "FlatBuffers Serialisation", "Assimp Import", "Detour TileCache", "Tork Editor Plugin", "In-Editor Modeling (Manifold-style)", "PCG Graph", "Cinematic Sequencer", "Camera Rig", "IK Retargeting", "PSO Cache / Shader Pre-warming", "Async Texture Streaming", "Material Parameter Collection", "Hi-Z GPU Occlusion Culling", "Contact Shadows / CAS / SSGI", "Unified Input / Haptics", "Hardware Auto-Tier Scalability", "Localization / Accessibility", "Scene Diff / Asset Lock", "Vehicle & Tire Physics Gem", "Rollback Netcode / Replay", "Structural Integrity", "AI Perception / EQS", "Active Ragdoll", "Quadruped Locomotion", "Living Ecosystem AI", "Foliage Interaction / Fire", "Persistent World / Encounters", "Encrypted VFS / Delta Patch", "Interactive Music", "GPU Particles / 2D Skeletal", "Anime / NPR Shading", "Parkour / Grapple Traversal", "Procedural City / Traffic", "Cloth / Hair Spring-Bone", "Qinggong Traversal", "Martial Combat Timing", "Social Memory / Bounty", "Flight-Sim Profile", "VAT / Impostor Crowd", "Vehicle Crash Deformation", "Witness / Wanted AI", "Mega-City Streaming / Buoyancy / Interest", "Tactical Destruction", "Kinesthetic Combat", "Living Ecology / World Evolution", "Base Automation / Creature Systems", "Competitive Netcode", "Replay / Observer / Voice Framing", "GPU Frame Graph / Pass Wiring", "Session / Save / Replication", "mimalloc Allocator", "Sandboxed Modding", "Debug Overlay / Gizmos", "daslang Scripting", "Quirrel Scripting", "Lua Scripting", "Tork Module Hub", "Terrain Sculpt / Paint", "BufferedVRAM Mirror", "MuJoCo Physics"] {
        let m = find(name).unwrap_or_else(|| panic!("missing {name}"));
        assert!(!m.licence.is_empty());
        assert!(!m.integration.is_empty());
    }
    // Only meshoptimizer claims Integrated today.
    let integrated: Vec<_> = MODULES.iter()
        .filter(|m| m.status == Status::Integrated).map(|m| m.name).collect();
    assert_eq!(integrated, vec!["meshoptimizer", "Steam Audio", "ozz-animation", "NVIDIA Blast", "NVIDIA Flow", "RVO2", "Tracy Profiler", "GameNetworkingSockets", "WaveFunctionCollapse", "FastNoiseLite", "Learned Motion Matching", "Basis Universal", "LZ4", "FFT Ocean", "enkiTS", "Brixelizer", "Radiance Cascades",
                     "FidelityFX FSR 3.1",
                     "SPlisHSPlasH", "NVIDIA FleX / PBF", "FFT Ocean Compute",
                     "XPBD Solver", "Runtime Virtual Texturing / Deformation", "Ink (Inkle)",
                     "Pure Data (libpd)", "SoLoud", "FluidSynth SoundFont",
                     "FFI Batch Bridge", "zstd", "FlatBuffers Serialisation", "Assimp Import", "Detour TileCache", "Tork Editor Plugin", "In-Editor Modeling (Manifold-style)", "PCG Graph", "Cinematic Sequencer", "Camera Rig", "IK Retargeting", "PSO Cache / Shader Pre-warming", "Async Texture Streaming", "Material Parameter Collection", "Hi-Z GPU Occlusion Culling", "Contact Shadows / CAS / SSGI", "Unified Input / Haptics", "Hardware Auto-Tier Scalability", "Localization / Accessibility", "Scene Diff / Asset Lock", "Vehicle & Tire Physics Gem", "Rollback Netcode / Replay", "Structural Integrity", "AI Perception / EQS", "Active Ragdoll", "Quadruped Locomotion", "Living Ecosystem AI", "Foliage Interaction / Fire", "Persistent World / Encounters", "Encrypted VFS / Delta Patch", "Interactive Music", "GPU Particles / 2D Skeletal", "Anime / NPR Shading", "Parkour / Grapple Traversal", "Procedural City / Traffic", "Cloth / Hair Spring-Bone", "Qinggong Traversal", "Martial Combat Timing", "Social Memory / Bounty", "Flight-Sim Profile", "VAT / Impostor Crowd", "Vehicle Crash Deformation", "Witness / Wanted AI", "Mega-City Streaming / Buoyancy / Interest", "Tactical Destruction", "Kinesthetic Combat", "Living Ecology / World Evolution", "Base Automation / Creature Systems", "Competitive Netcode", "Replay / Observer / Voice Framing", "GPU Frame Graph / Pass Wiring", "Session / Save / Replication", "mimalloc Allocator", "Sandboxed Modding", "Debug Overlay / Gizmos", "daslang Scripting", "Quirrel Scripting", "Lua Scripting", "Tork Module Hub", "Terrain Sculpt / Paint", "BufferedVRAM Mirror", "MuJoCo Physics"]);
}

#[test]
fn meshoptimizer_simplifies_grid() {
    // 20x20 grid plane, 800 triangles.
    let n = 21usize;
    let mut positions = Vec::new();
    for z in 0..n {
        for x in 0..n {
            positions.push([x as f32, ((x * z) % 3) as f32 * 0.1, z as f32]);
        }
    }
    let mut indices = Vec::new();
    for z in 0..n - 1 {
        for x in 0..n - 1 {
            let a = (z * n + x) as u32;
            let b = a + 1;
            let c = a + n as u32;
            let d = c + 1;
            indices.extend([a, c, b, b, c, d]);
        }
    }
    let simplified = simplify_mesh(&indices, &positions, 0.25, 0.1);
    assert!(simplified.len() < indices.len(), "{} vs {}", simplified.len(), indices.len());
    assert_eq!(simplified.len() % 3, 0);
    assert!(simplified.iter().all(|&i| (i as usize) < positions.len()));
}


#[test]
fn lz4_roundtrip_compresses() {
    let data = vec![b'a'; 10_000];
    let compressed = tork_modules::compress(&data);
    assert!(compressed.len() < data.len() / 10);
    assert_eq!(tork_modules::decompress(&compressed).unwrap(), data);
    assert!(tork_modules::decompress(&[1, 2, 3]).is_none());
}
