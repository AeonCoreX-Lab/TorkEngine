//! CPU verification of the frame graph: scheduling, barriers,
//! lifetimes/aliasing, dispatch sizing, validation errors, the
//! standard frame preset and the PSO prewarm plan.
//!
//! No GPU is involved: this proves the wiring logic the Godot
//! harness executes, not any dispatch on hardware.

use tork_gpu::{
    ceil_div, dispatch_groups, standard_frame, CompileOptions, FrameConfig, FrameGraph, GiMode,
    GraphError, HazardKind, PassDesc, PrewarmPriority, ResourceDesc, ResourceId, ScheduleStep,
    UpscaleBackend,
};

fn compile(graph: &FrameGraph) -> tork_gpu::CompiledGraph {
    graph.compile(CompileOptions::default()).unwrap()
}

#[test]
fn dispatch_sizing_is_ceiling_division() {
    assert_eq!(ceil_div(1920, 8), 240);
    assert_eq!(ceil_div(1080, 8), 135);
    assert_eq!(ceil_div(1081, 8), 136);
    assert_eq!(ceil_div(0, 8), 0);
    assert_eq!(ceil_div(64, 64), 1);
    assert_eq!(ceil_div(65, 64), 2);
    assert_eq!(dispatch_groups([1920, 1080, 1], [8, 8, 1]), [240, 135, 1]);
    assert_eq!(dispatch_groups([262_144, 1, 1], [64, 1, 1]), [4096, 1, 1]);
}

#[test]
fn duplicate_resource_and_pass_names_are_rejected() {
    let mut graph = FrameGraph::new();
    graph
        .add_resource(ResourceDesc::buffer("state", 64))
        .unwrap();
    assert_eq!(
        graph.add_resource(ResourceDesc::buffer("state", 64)),
        Err(GraphError::DuplicateResource {
            name: "state".into()
        })
    );
    graph.add_pass(PassDesc::new("step", "s.glsl")).unwrap();
    assert_eq!(
        graph.add_pass(PassDesc::new("step", "s.glsl")),
        Err(GraphError::DuplicatePass {
            name: "step".into()
        })
    );
}

#[test]
fn undeclared_resource_is_a_typed_error() {
    let mut graph = FrameGraph::new();
    graph
        .add_pass(PassDesc::new("rogue", "s.glsl").read(ResourceId(7)))
        .unwrap();
    assert_eq!(
        graph.compile(CompileOptions::default()),
        Err(GraphError::UndeclaredResource {
            pass: "rogue".into(),
            resource: 7
        })
    );
}

#[test]
fn conflicting_use_requires_read_write() {
    let mut graph = FrameGraph::new();
    let buf = graph
        .add_resource(ResourceDesc::buffer("buf", 64).imported())
        .unwrap();
    graph
        .add_pass(PassDesc::new("bad", "s.glsl").read(buf).write(buf))
        .unwrap();
    assert!(matches!(
        graph.compile(CompileOptions::default()),
        Err(GraphError::ConflictingUse { .. })
    ));
}

#[test]
fn invalid_workgroup_and_empty_dispatch_are_rejected() {
    let mut graph = FrameGraph::new();
    graph
        .add_pass(PassDesc::new("wg", "s.glsl").workgroup([0, 8, 1]))
        .unwrap();
    assert!(matches!(
        graph.compile(CompileOptions::default()),
        Err(GraphError::InvalidWorkgroup { .. })
    ));

    let mut graph = FrameGraph::new();
    graph
        .add_pass(PassDesc::new("empty", "s.glsl").extent2d(0, 1080))
        .unwrap();
    assert!(matches!(
        graph.compile(CompileOptions::default()),
        Err(GraphError::EmptyDispatch { .. })
    ));
}

#[test]
fn explicit_dependency_cycle_is_detected() {
    let mut graph = FrameGraph::new();
    graph
        .add_pass(PassDesc::new("a", "s.glsl").depends_on("b"))
        .unwrap();
    graph
        .add_pass(PassDesc::new("b", "s.glsl").depends_on("a"))
        .unwrap();
    match graph.compile(CompileOptions::default()) {
        Err(GraphError::Cycle { passes }) => {
            assert_eq!(passes, vec!["a".to_string(), "b".to_string()]);
        }
        other => panic!("expected cycle error, got {other:?}"),
    }
}

#[test]
fn unknown_dependency_is_a_typed_error() {
    let mut graph = FrameGraph::new();
    graph
        .add_pass(PassDesc::new("a", "s.glsl").depends_on("ghost"))
        .unwrap();
    assert!(matches!(
        graph.compile(CompileOptions::default()),
        Err(GraphError::UnknownDependency { .. })
    ));
}

#[test]
fn explicit_dependencies_reorder_the_schedule() {
    let mut graph = FrameGraph::new();
    graph
        .add_pass(PassDesc::new("second", "s.glsl").depends_on("first"))
        .unwrap();
    graph.add_pass(PassDesc::new("first", "s.glsl")).unwrap();
    let compiled = compile(&graph);
    assert_eq!(compiled.pass_names(), vec!["first", "second"]);
}

#[test]
fn read_after_write_gets_an_automatic_barrier() {
    let mut graph = FrameGraph::new();
    let tex = graph
        .add_resource(ResourceDesc::texture("work", 64, 64, 4))
        .unwrap();
    let out = graph
        .add_resource(ResourceDesc::texture("out", 64, 64, 4))
        .unwrap();
    graph
        .add_pass(PassDesc::new("produce", "s.glsl").write(tex))
        .unwrap();
    graph
        .add_pass(PassDesc::new("consume", "s.glsl").read(tex).write(out))
        .unwrap();
    let compiled = compile(&graph);
    assert_eq!(compiled.barriers.len(), 1);
    let barrier = &compiled.barriers[0];
    assert_eq!(barrier.hazard, HazardKind::ReadAfterWrite);
    assert_eq!(barrier.resource_name, "work");
    assert_eq!(barrier.before_pass, 1);
    // Schedule: dispatch, barrier, dispatch.
    assert!(matches!(compiled.steps[0], ScheduleStep::Dispatch { .. }));
    assert!(matches!(compiled.steps[1], ScheduleStep::Barrier { .. }));
    assert!(matches!(compiled.steps[2], ScheduleStep::Dispatch { .. }));
}

#[test]
fn write_after_write_and_write_after_read_are_barriered() {
    // WAW: two writers of one transient.
    let mut graph = FrameGraph::new();
    let buf = graph.add_resource(ResourceDesc::buffer("buf", 64)).unwrap();
    graph
        .add_pass(PassDesc::new("w1", "s.glsl").write(buf))
        .unwrap();
    graph
        .add_pass(PassDesc::new("w2", "s.glsl").write(buf))
        .unwrap();
    let compiled = compile(&graph);
    assert_eq!(compiled.barriers.len(), 1);
    assert_eq!(compiled.barriers[0].hazard, HazardKind::WriteAfterWrite);

    // WAR: reader of imported state, then an in-place writer.
    let mut graph = FrameGraph::new();
    let state = graph
        .add_resource(ResourceDesc::buffer("state", 64).imported())
        .unwrap();
    let out = graph.add_resource(ResourceDesc::buffer("out", 64)).unwrap();
    graph
        .add_pass(PassDesc::new("read", "s.glsl").read(state).write(out))
        .unwrap();
    graph
        .add_pass(PassDesc::new("update", "s.glsl").read_write(state))
        .unwrap();
    let compiled = compile(&graph);
    assert_eq!(compiled.barriers.len(), 1);
    assert_eq!(compiled.barriers[0].hazard, HazardKind::WriteAfterRead);
}

#[test]
fn read_after_read_needs_no_barrier() {
    let mut graph = FrameGraph::new();
    let depth = graph
        .add_resource(ResourceDesc::texture("depth", 64, 64, 4).imported())
        .unwrap();
    let a = graph
        .add_resource(ResourceDesc::texture("a", 64, 64, 4))
        .unwrap();
    let b = graph
        .add_resource(ResourceDesc::texture("b", 64, 64, 4))
        .unwrap();
    graph
        .add_pass(PassDesc::new("r1", "s.glsl").read(depth).write(a))
        .unwrap();
    graph
        .add_pass(PassDesc::new("r2", "s.glsl").read(depth).write(b))
        .unwrap();
    let compiled = compile(&graph);
    assert!(compiled.barriers.is_empty());
}

#[test]
fn hazard_without_auto_barriers_is_an_error() {
    let mut graph = FrameGraph::new();
    let buf = graph.add_resource(ResourceDesc::buffer("buf", 64)).unwrap();
    graph
        .add_pass(PassDesc::new("w1", "s.glsl").write(buf))
        .unwrap();
    graph
        .add_pass(PassDesc::new("w2", "s.glsl").write(buf))
        .unwrap();
    let err = graph
        .compile(CompileOptions {
            auto_barriers: false,
        })
        .unwrap_err();
    assert_eq!(
        err,
        GraphError::HazardWithoutBarrier {
            resource: "buf".into(),
            first_pass: "w1".into(),
            second_pass: "w2".into(),
            hazard: HazardKind::WriteAfterWrite,
        }
    );
}

#[test]
fn reading_unwritten_transient_is_rejected_but_imported_is_fine() {
    let mut graph = FrameGraph::new();
    let tex = graph
        .add_resource(ResourceDesc::texture("work", 64, 64, 4))
        .unwrap();
    graph
        .add_pass(PassDesc::new("early", "s.glsl").read(tex))
        .unwrap();
    assert!(matches!(
        graph.compile(CompileOptions::default()),
        Err(GraphError::UninitializedRead { .. })
    ));

    let mut graph = FrameGraph::new();
    let depth = graph
        .add_resource(ResourceDesc::texture("depth", 64, 64, 4).imported())
        .unwrap();
    let out = graph
        .add_resource(ResourceDesc::texture("out", 64, 64, 4))
        .unwrap();
    graph
        .add_pass(PassDesc::new("hiz", "s.glsl").read(depth).write(out))
        .unwrap();
    assert!(graph.compile(CompileOptions::default()).is_ok());
}

#[test]
fn lifetimes_track_first_and_last_use() {
    let compiled = compile(&standard_frame(&FrameConfig::default()).unwrap());
    let spectrum = compiled.lifetime("ocean_spectrum").unwrap();
    assert_eq!(spectrum.first_use, compiled.pass_index("ocean_spectrum"));
    assert_eq!(spectrum.last_use, compiled.pass_index("ocean_ifft"));
    assert_eq!(spectrum.span(), 2);
    // Imported scene depth is read by gi, hiz and upscale: long span,
    // never aliased.
    let depth = compiled.lifetime("scene_depth").unwrap();
    assert_eq!(depth.alias_slot, None);
    assert!(depth.span() > 2);
}

#[test]
fn disjoint_transients_share_an_alias_slot_overlapping_do_not() {
    let mut graph = FrameGraph::new();
    let a = graph.add_resource(ResourceDesc::buffer("a", 1024)).unwrap();
    let b = graph.add_resource(ResourceDesc::buffer("b", 2048)).unwrap();
    let c = graph.add_resource(ResourceDesc::buffer("c", 512)).unwrap();
    let sink = graph
        .add_resource(ResourceDesc::buffer("sink", 64))
        .unwrap();
    // a lives passes 0..=1, b lives 2..=3 (disjoint from a),
    // c lives 1..=3 (overlaps both).
    graph
        .add_pass(PassDesc::new("p0", "s.glsl").write(a))
        .unwrap();
    graph
        .add_pass(PassDesc::new("p1", "s.glsl").read(a).write(c))
        .unwrap();
    graph
        .add_pass(PassDesc::new("p2", "s.glsl").write(b))
        .unwrap();
    graph
        .add_pass(PassDesc::new("p3", "s.glsl").read(b).read(c).write(sink))
        .unwrap();
    let compiled = compile(&graph);
    let slot = |name: &str| compiled.lifetime(name).unwrap().alias_slot.unwrap();
    assert_eq!(slot("a"), slot("b"), "disjoint lifetimes must alias");
    assert_ne!(slot("a"), slot("c"), "overlapping lifetimes must not alias");
    // Aliased peak: max(a,b) + c + sink-slot reuse... sink starts at
    // pass 3, overlapping b and c, so it needs the freed a/b slot?
    // No: b is live at pass 3, so sink gets its own slot.
    assert_eq!(compiled.alias_slot_count(), 3);
    assert_eq!(compiled.aliased_transient_bytes(), 2048 + 512 + 64);
}

#[test]
fn standard_frame_preset_wires_all_modules_in_order() {
    let compiled = compile(&standard_frame(&FrameConfig::default()).unwrap());
    let names = compiled.pass_names();
    assert_eq!(
        names,
        vec![
            "ocean_spectrum",
            "ocean_ifft",
            "deform_update",
            "foliage_bend",
            "particle_integrate",
            "gi_update",
            "hiz_build",
            "postfx",
            "upscale_fsr",
        ]
    );
    // Every pass names the module it mirrors.
    let modules: Vec<&str> = compiled.passes.iter().map(|p| p.source_module).collect();
    assert_eq!(
        modules,
        vec![
            "tork_ocean",
            "tork_ocean",
            "tork_deform",
            "tork_foliage",
            "tork_particle",
            "tork_gi",
            "tork_hiz",
            "tork_postfx",
            "tork_upscale",
        ]
    );
    // Barriers exist where the wiring is dependent: ocean FFT chain,
    // foliage -> particle, postfx -> upscale at minimum.
    let barrier_pairs: Vec<(&str, &str)> = compiled
        .barriers
        .iter()
        .map(|b| (b.first_pass.as_str(), b.second_pass.as_str()))
        .collect();
    assert!(barrier_pairs.contains(&("ocean_spectrum", "ocean_ifft")));
    assert!(barrier_pairs.contains(&("foliage_bend", "particle_integrate")));
    assert!(barrier_pairs.contains(&("postfx", "upscale_fsr")));
}

#[test]
fn default_preset_has_no_xess_or_flex_and_fsr_is_default() {
    assert_eq!(FrameConfig::default().upscale, UpscaleBackend::Fsr);
    let compiled = compile(&standard_frame(&FrameConfig::default()).unwrap());
    for name in compiled.pass_names() {
        let lower = name.to_lowercase();
        assert!(
            !lower.contains("xess"),
            "XeSS must never be default: {name}"
        );
        assert!(
            !lower.contains("flex"),
            "FleX must never be default: {name}"
        );
    }
    // XeSS appears only on explicit opt-in, replacing FSR.
    let config = FrameConfig {
        upscale: UpscaleBackend::XeSsOptIn,
        ..FrameConfig::default()
    };
    let compiled = compile(&standard_frame(&config).unwrap());
    assert!(compiled.pass_index("upscale_xess_opt_in").is_some());
    assert!(compiled.pass_index("upscale_fsr").is_none());
}

#[test]
fn preset_rewires_when_stages_are_disabled() {
    // Everything optional off: only the upscale pass remains,
    // reading scene colour directly.
    let config = FrameConfig {
        ocean: false,
        deform: false,
        foliage: false,
        particles: false,
        gi: false,
        hiz: false,
        postfx: false,
        ..FrameConfig::default()
    };
    let compiled = compile(&standard_frame(&config).unwrap());
    assert_eq!(compiled.pass_names(), vec!["upscale_fsr"]);

    // Native resolution, no upscale pass at all.
    let config = FrameConfig {
        upscale: UpscaleBackend::None,
        ..config
    };
    let compiled = compile(&standard_frame(&config).unwrap());
    assert!(compiled.passes.is_empty());

    // Odd resolutions still compile (extents are clamped, groups ceil).
    let config = FrameConfig {
        width: 1365,
        height: 767,
        ..FrameConfig::default()
    };
    assert!(standard_frame(&config)
        .unwrap()
        .compile(CompileOptions::default())
        .is_ok());
}

#[test]
fn prewarm_plan_is_priority_ordered_with_budget() {
    let compiled = compile(&standard_frame(&FrameConfig::default()).unwrap());
    let plan = compiled.prewarm_plan();
    assert_eq!(plan.entries.len(), compiled.passes.len());
    // Critical passes (hiz, upscale) drain first, in schedule order.
    assert_eq!(plan.entries[0].pass_name, "hiz_build");
    assert_eq!(plan.entries[1].pass_name, "upscale_fsr");
    assert!(plan
        .entries
        .iter()
        .all(|e| e.priority <= PrewarmPriority::Critical));
    let priorities: Vec<PrewarmPriority> = plan.entries.iter().map(|e| e.priority).collect();
    let mut sorted = priorities.clone();
    sorted.sort_by(|a, b| b.cmp(a));
    assert_eq!(priorities, sorted);
    assert!(plan.total_estimated_ms > 0.0);
    // A tight budget defers what does not fit instead of starting it.
    let first_two_ms = plan.entries[0].estimated_compile_ms + plan.entries[1].estimated_compile_ms;
    let within = plan.within_budget(first_two_ms);
    assert!(within.len() >= 2);
    assert_eq!(within[0].pass_name, "hiz_build");
    assert!(plan.within_budget(0.0).is_empty());
}

#[test]
fn compiled_steps_dispatch_every_pass_once_with_groups() {
    let config = FrameConfig::default();
    let compiled = compile(&standard_frame(&config).unwrap());
    let dispatches: Vec<(usize, [u32; 3])> = compiled
        .steps
        .iter()
        .filter_map(|s| match s {
            ScheduleStep::Dispatch { pass_index, groups } => Some((*pass_index, *groups)),
            ScheduleStep::Barrier { .. } => None,
        })
        .collect();
    assert_eq!(dispatches.len(), compiled.passes.len());
    for (idx, groups) in dispatches {
        assert_eq!(groups, compiled.passes[idx].groups());
        assert!(groups.iter().all(|g| *g > 0));
    }
    // Particle pass: 262144 items / 64 threads = 4096 groups.
    let particle = &compiled.passes[compiled.pass_index("particle_integrate").unwrap()];
    assert_eq!(particle.groups(), [4096, 1, 1]);
    // Hi-Z pass covers half resolution with 8x8 workgroups.
    let hiz = &compiled.passes[compiled.pass_index("hiz_build").unwrap()];
    assert_eq!(hiz.groups(), [120, 68, 1]);
}

#[test]
fn cascade_gi_preset_wires_voxelise_classify_top_down_sample() {
    let config = FrameConfig {
        gi_mode: GiMode::Cascade,
        ..FrameConfig::default()
    };
    let compiled = compile(&standard_frame(&config).unwrap());
    let names = compiled.pass_names();
    let gi_names: Vec<&str> = names
        .iter()
        .copied()
        .filter(|n| n.starts_with("gi_"))
        .collect();
    assert_eq!(
        gi_names,
        vec![
            "gi_voxelise",
            "gi_probe_classify_0",
            "gi_probe_classify_1",
            "gi_probe_classify_2",
            "gi_probe_classify_3",
            // Top-down merge order.
            "gi_cascade_3",
            "gi_cascade_2",
            "gi_cascade_1",
            "gi_cascade_0",
            "gi_cascade_sample",
        ]
    );
    assert!(compiled.pass_index("gi_update").is_none());
    assert!(compiled.pass_index("ssgi_raymarch").is_none());
    // Barriers: voxelise -> classify (atlas RAW), classify ->
    // cascade (probes RAW), cascade levels (rays WAW), sample.
    let barrier_pairs: Vec<(&str, &str)> = compiled
        .barriers
        .iter()
        .map(|b| (b.first_pass.as_str(), b.second_pass.as_str()))
        .collect();
    assert!(barrier_pairs.contains(&("gi_voxelise", "gi_probe_classify_0")));
    assert!(barrier_pairs.contains(&("gi_cascade_3", "gi_cascade_2")));
    assert!(barrier_pairs.contains(&("gi_cascade_0", "gi_cascade_sample")));
    // Level 0 cascade dispatch covers its full ray count:
    // bounds 16x8x16 at spacing 0.5 -> 33x17x33 probes, 16 rays.
    let level0 = &compiled.passes[compiled.pass_index("gi_cascade_0").unwrap()];
    assert_eq!(level0.extent[0], 33 * 17 * 33 * 16);
    assert_eq!(level0.workgroup, [64, 1, 1]);
}

#[test]
fn ssgi_and_combined_gi_preset_wiring() {
    let config = FrameConfig {
        gi_mode: GiMode::Ssgi,
        ..FrameConfig::default()
    };
    let compiled = compile(&standard_frame(&config).unwrap());
    assert!(compiled.pass_index("ssgi_raymarch").is_some());
    assert!(compiled.pass_index("ssgi_denoise").is_some());
    assert!(compiled.pass_index("gi_cascade_0").is_none());
    let barrier_pairs: Vec<(&str, &str)> = compiled
        .barriers
        .iter()
        .map(|b| (b.first_pass.as_str(), b.second_pass.as_str()))
        .collect();
    assert!(barrier_pairs.contains(&("ssgi_raymarch", "ssgi_denoise")));
    assert!(barrier_pairs.contains(&("ssgi_denoise", "postfx")));

    // Combined: cascade sample feeds denoise's additive input.
    let config = FrameConfig {
        gi_mode: GiMode::CascadeSsgi,
        ..FrameConfig::default()
    };
    let compiled = compile(&standard_frame(&config).unwrap());
    let names = compiled.pass_names();
    let sample = names
        .iter()
        .position(|n| *n == "gi_cascade_sample")
        .unwrap();
    let raymarch = names.iter().position(|n| *n == "ssgi_raymarch").unwrap();
    let denoise = names.iter().position(|n| *n == "ssgi_denoise").unwrap();
    assert!(sample < raymarch && raymarch < denoise);
    let barrier_pairs: Vec<(&str, &str)> = compiled
        .barriers
        .iter()
        .map(|b| (b.first_pass.as_str(), b.second_pass.as_str()))
        .collect();
    assert!(barrier_pairs.contains(&("gi_cascade_sample", "ssgi_denoise")));
    // Default mode stays the cheap screen-space gather.
    assert_eq!(FrameConfig::default().gi_mode, GiMode::ScreenSpace);
}

#[test]
fn brixel_gi_preset_wires_two_level_cache_pipeline() {
    let config = FrameConfig {
        gi_mode: GiMode::Brixel,
        ..FrameConfig::default()
    };
    assert!(config.gi_mode.uses_brixel());
    assert!(config.gi_mode.uses_world_gi());
    assert!(!config.gi_mode.uses_cascade());
    assert!(!config.gi_mode.uses_ssgi());
    let compiled = compile(&standard_frame(&config).unwrap());
    let names = compiled.pass_names();
    let gi_names: Vec<&str> = names
        .iter()
        .copied()
        .filter(|n| n.starts_with("gi_"))
        .collect();
    assert_eq!(
        gi_names,
        vec![
            "gi_voxelise",
            "gi_brixel_inject",
            "gi_brixel_cache_update",
            "gi_brixel_probe_spawn",
            "gi_brixel_probe_fill",
            "gi_brixel_probe_project",
            "gi_brixel_irradiance_update",
            "gi_brixel_resolve",
        ]
    );
    assert!(compiled.pass_index("gi_update").is_none());
    assert!(compiled.pass_index("gi_cascade_0").is_none());
    assert!(compiled.pass_index("ssgi_raymarch").is_none());
    // Barriers follow the cache data flow: injection accumulators
    // into cache update, cache + atlas into probe fill, probe
    // rays into projection, SH accumulator into irradiance
    // update, updated SH into resolve.
    let barrier_pairs: Vec<(&str, &str)> = compiled
        .barriers
        .iter()
        .map(|b| (b.first_pass.as_str(), b.second_pass.as_str()))
        .collect();
    for pair in [
        ("gi_brixel_inject", "gi_brixel_cache_update"),
        ("gi_brixel_cache_update", "gi_brixel_probe_fill"),
        ("gi_voxelise", "gi_brixel_probe_fill"),
        ("gi_brixel_probe_spawn", "gi_brixel_probe_fill"),
        ("gi_brixel_probe_fill", "gi_brixel_probe_project"),
        ("gi_brixel_probe_project", "gi_brixel_irradiance_update"),
        ("gi_brixel_irradiance_update", "gi_brixel_resolve"),
    ] {
        assert!(barrier_pairs.contains(&pair), "missing barrier {pair:?}");
    }
    // Probe fill dispatch: 1920x1080 at tile 16 -> 120x68 probes,
    // 8x8 octahedral rays each.
    let fill = &compiled.passes[compiled.pass_index("gi_brixel_probe_fill").unwrap()];
    assert_eq!(fill.extent[0], 120 * 68 * 64);
    assert_eq!(fill.workgroup, [64, 1, 1]);
    // Cache update covers every radiance texel of every brick.
    let update =
        &compiled.passes[compiled.pass_index("gi_brixel_cache_update").unwrap()];
    assert_eq!(update.extent[0], 1024 * 64);

    // Combined: brixel resolve feeds SSGI denoise's additive
    // input, mirroring CascadeSsgi.
    let config = FrameConfig {
        gi_mode: GiMode::BrixelSsgi,
        ..FrameConfig::default()
    };
    assert!(config.gi_mode.uses_brixel() && config.gi_mode.uses_ssgi());
    let compiled = compile(&standard_frame(&config).unwrap());
    let names = compiled.pass_names();
    let resolve = names
        .iter()
        .position(|n| *n == "gi_brixel_resolve")
        .unwrap();
    let denoise = names.iter().position(|n| *n == "ssgi_denoise").unwrap();
    assert!(resolve < denoise);
    let barrier_pairs: Vec<(&str, &str)> = compiled
        .barriers
        .iter()
        .map(|b| (b.first_pass.as_str(), b.second_pass.as_str()))
        .collect();
    assert!(barrier_pairs.contains(&("gi_brixel_resolve", "ssgi_denoise")));
}

#[test]
fn instancing_preset_adds_cull_chain_after_hiz() {
    // Off by default: the standard frame does not dispatch it.
    let compiled = compile(&standard_frame(&FrameConfig::default()).unwrap());
    assert!(compiled.pass_index("instance_cull").is_none());
    let config = FrameConfig {
        instancing: true,
        instance_count: 100_000,
        ..FrameConfig::default()
    };
    let compiled = compile(&standard_frame(&config).unwrap());
    let names = compiled.pass_names();
    let pos = |name: &str| names.iter().position(|n| *n == name).unwrap();
    assert!(pos("hiz_build") < pos("instance_cull"));
    assert!(pos("instance_cull") < pos("instance_scan"));
    assert!(pos("instance_scan") < pos("instance_compact"));
    assert!(pos("instance_compact") < pos("instance_clear_tail"));
    // Dependent passes are barrier-separated.
    let barrier_pairs: Vec<(&str, &str)> = compiled
        .barriers
        .iter()
        .map(|b| (b.first_pass.as_str(), b.second_pass.as_str()))
        .collect();
    assert!(barrier_pairs.contains(&("instance_cull", "instance_scan")));
    assert!(barrier_pairs.contains(&("instance_compact", "instance_clear_tail")));
}
