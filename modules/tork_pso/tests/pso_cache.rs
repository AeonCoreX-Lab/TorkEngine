use tork_pso::*;

fn desc(vs: u64, fs: u64) -> PsoDescriptor {
    PsoDescriptor::graphics(vs, fs)
}

#[test]
fn key_is_stable_and_label_independent() {
    let a = desc(11, 22);
    let mut b = desc(11, 22);
    b.label = "renamed pipeline".into();
    assert_eq!(a.key(), b.key());
    assert_eq!(a.key(), a.clone().key());
    // Canonical round-trip preserves the key exactly.
    let restored = PsoDescriptor::from_canonical_bytes(&a.canonical_bytes()).unwrap();
    assert_eq!(restored.key(), a.key());
}

#[test]
fn key_changes_with_any_state_difference() {
    let base = desc(11, 22);
    let variants = [
        desc(12, 22),
        desc(11, 23),
        {
            let mut d = base.clone();
            d.blend[0] = BlendState::alpha_blend();
            d
        },
        {
            let mut d = base.clone();
            d.depth.compare = CompareFunc::LessEqual;
            d
        },
        {
            let mut d = base.clone();
            d.raster.cull = CullMode::None;
            d
        },
        {
            let mut d = base.clone();
            d.color_formats = vec![TextureFormat::Rgba16Float];
            d
        },
        {
            let mut d = base.clone();
            d.vertex_layouts = vec![VertexBufferLayout {
                stride: 32,
                input_rate: InputRate::Vertex,
                attributes: vec![VertexAttribute {
                    location: 0,
                    format: VertexFormat::Float32x3,
                    offset: 0,
                }],
            }];
            d
        },
        {
            let mut d = base.clone();
            d.sample_count = 4;
            d
        },
    ];
    for v in &variants {
        assert_ne!(v.key(), base.key(), "variant must differ: {v:?}");
    }
}

#[test]
fn invalid_descriptors_are_rejected() {
    let mut cache = PsoCache::new();
    assert!(cache.insert(desc(0, 1)).is_err()); // no vertex shader
    let mut bad = desc(1, 2);
    bad.blend.clear(); // blend/target count mismatch
    assert!(cache.insert(bad).is_err());
    let mut bad2 = desc(1, 2);
    bad2.depth_format = None; // depth test on, no depth format
    assert!(cache.insert(bad2).is_err());
}

#[test]
fn cache_stats_track_hits_and_misses() {
    let mut cache = PsoCache::new();
    let a = desc(1, 2);
    let b = desc(3, 4);
    assert!(cache.get(&a).is_none()); // miss
    let mut compiles = 0;
    let h1 = cache
        .get_or_compile(&a, |_| {
            compiles += 1;
            Ok::<(), String>(())
        })
        .unwrap();
    let h2 = cache
        .get_or_compile(&a, |_| {
            compiles += 1;
            Ok::<(), String>(())
        })
        .unwrap();
    assert_eq!(h1, h2);
    assert_eq!(compiles, 1, "second request must not recompile");
    assert!(cache.get(&b).is_none());
    let stats = cache.stats();
    // get miss + get_or_compile miss + hit + get miss
    assert_eq!(stats.misses, 3);
    assert_eq!(stats.hits, 1);
    assert_eq!(stats.inserts, 1);
    assert!((stats.hit_ratio() - 0.25).abs() < 1e-9);
}

#[test]
fn compile_failure_is_not_cached() {
    let mut cache = PsoCache::new();
    let a = desc(1, 2);
    let err = cache.get_or_compile(&a, |_| Err::<(), _>("driver said no"));
    assert!(matches!(err, Err(CompileError::Compile("driver said no"))));
    assert!(cache.is_empty());
}

#[test]
fn lru_capacity_evicts_oldest() {
    let mut cache = PsoCache::with_capacity(Some(2));
    cache.insert(desc(1, 1)).unwrap();
    cache.insert(desc(2, 2)).unwrap();
    assert!(cache.get(&desc(1, 1)).is_some()); // touch 1 -> 2 is LRU
    cache.insert(desc(3, 3)).unwrap();
    assert_eq!(cache.len(), 2);
    assert!(cache.contains(&desc(1, 1)));
    assert!(!cache.contains(&desc(2, 2)));
    assert_eq!(cache.stats().evictions, 1);
}

#[test]
fn prewarm_respects_item_and_time_budgets() {
    let mut cache = PsoCache::new();
    let mut queue = PrewarmQueue::new();
    for i in 1..=6u64 {
        queue
            .enqueue_with_estimate(desc(i, i), Priority::Normal, Some(1.0))
            .unwrap();
    }
    // Time budget: 2.5 ms at 1 ms each -> exactly 2 items.
    let report = queue.process(
        &mut cache,
        PrewarmBudget { max_items: 100, max_estimated_ms: 2.5 },
        |_| Ok::<(), String>(()),
        |_, _| {},
    );
    assert_eq!(report.compiled.len(), 2);
    assert!(report.estimated_ms_spent <= 2.5);
    assert_eq!(report.remaining, 4);
    // Item budget: 1 item despite ample time.
    let report = queue.process(
        &mut cache,
        PrewarmBudget { max_items: 1, max_estimated_ms: 100.0 },
        |_| Ok::<(), String>(()),
        |_, _| {},
    );
    assert_eq!(report.compiled.len(), 1);
    assert_eq!(cache.len(), 3);
}

#[test]
fn prewarm_priority_order_and_dedup() {
    let mut cache = PsoCache::new();
    let mut queue = PrewarmQueue::new();
    let low = desc(1, 1);
    let crit = desc(2, 2);
    let high = desc(3, 3);
    queue.enqueue(low.clone(), Priority::Low).unwrap();
    queue.enqueue(crit.clone(), Priority::Critical).unwrap();
    queue.enqueue(high.clone(), Priority::High).unwrap();
    assert!(!queue.enqueue(crit.clone(), Priority::Low).unwrap(), "duplicate");
    assert_eq!(queue.len(), 3);
    let report = queue.process(
        &mut cache,
        PrewarmBudget::loading(1000.0),
        |_| Ok::<(), String>(()),
        |_, _| {},
    );
    assert_eq!(report.compiled, vec![crit.key(), high.key(), low.key()]);
}

#[test]
fn prewarm_oversized_item_is_deferred_not_started() {
    let mut cache = PsoCache::new();
    let mut queue = PrewarmQueue::new();
    queue
        .enqueue_with_estimate(desc(1, 1), Priority::Critical, Some(50.0))
        .unwrap();
    let report = queue.process(
        &mut cache,
        PrewarmBudget::per_frame(),
        |_| Ok::<(), String>(()),
        |_, _| {},
    );
    assert!(report.compiled.is_empty());
    assert_eq!(report.oversized_deferred, 1);
    assert_eq!(report.remaining, 1);
}

#[test]
fn prewarm_skips_already_cached() {
    let mut cache = PsoCache::new();
    cache.insert(desc(1, 1)).unwrap();
    let mut queue = PrewarmQueue::new();
    queue.enqueue(desc(1, 1), Priority::High).unwrap();
    let report = queue.process(
        &mut cache,
        PrewarmBudget::loading(100.0),
        |_| -> std::result::Result<(), String> {
            panic!("must not compile an already-cached pipeline")
        },
        |_, _| {},
    );
    assert_eq!(report.already_cached, 1);
    assert!(report.compiled.is_empty());
}

fn sample_manifest() -> (Manifest, Vec<u8>) {
    let mut cache = PsoCache::new();
    cache.insert(desc(1, 2)).unwrap();
    let mut fancy = desc(3, 4);
    fancy.blend[0] = BlendState::alpha_blend();
    fancy.vertex_layouts = vec![VertexBufferLayout {
        stride: 24,
        input_rate: InputRate::Instance,
        attributes: vec![
            VertexAttribute { location: 0, format: VertexFormat::Float32x3, offset: 0 },
            VertexAttribute { location: 1, format: VertexFormat::Float32x2, offset: 12 },
        ],
    }];
    cache.insert(fancy).unwrap();
    let manifest = Manifest::from_cache(&cache, "0.4.0", "driver-551.86");
    let bytes = manifest.serialise();
    (manifest, bytes)
}

#[test]
fn manifest_round_trip() {
    let (manifest, bytes) = sample_manifest();
    let restored = Manifest::deserialise(&bytes).unwrap();
    assert_eq!(restored.engine_version, "0.4.0");
    assert_eq!(restored.driver_version, "driver-551.86");
    assert_eq!(restored.keys(), manifest.keys());
    // Serialising the restored manifest reproduces identical bytes.
    assert_eq!(restored.serialise(), bytes);
}

#[test]
fn manifest_corruption_is_rejected() {
    let (_m, bytes) = sample_manifest();
    // Flip a payload byte.
    let mut corrupted = bytes.clone();
    let mid = corrupted.len() / 2;
    corrupted[mid] ^= 0xff;
    assert!(matches!(
        Manifest::deserialise(&corrupted),
        Err(PsoError::ChecksumMismatch { .. })
    ));
    // Truncation.
    assert!(Manifest::deserialise(&bytes[..bytes.len() - 10]).is_err());
    assert!(Manifest::deserialise(&bytes[..5]).is_err());
    // Bad magic.
    let mut bad_magic = bytes.clone();
    bad_magic[0] = b'X';
    assert!(matches!(Manifest::deserialise(&bad_magic), Err(PsoError::BadMagic)));
}

#[test]
fn manifest_invalidated_by_driver_or_engine_change() {
    let (manifest, _bytes) = sample_manifest();
    assert!(manifest.validate_for("0.4.0", "driver-551.86").is_ok());
    assert!(matches!(
        manifest.validate_for("0.4.0", "driver-560.00"),
        Err(PsoError::VersionInvalidated { field: "driver version", .. })
    ));
    assert!(matches!(
        manifest.validate_for("0.5.0", "driver-551.86"),
        Err(PsoError::VersionInvalidated { field: "engine version", .. })
    ));
    // Seeding refuses on mismatch, seeds on match.
    let mut cache = PsoCache::new();
    assert!(manifest.seed_cache(&mut cache, "0.4.0", "driver-560.00").is_err());
    assert!(cache.is_empty());
    let seeded = manifest.seed_cache(&mut cache, "0.4.0", "driver-551.86").unwrap();
    assert_eq!(seeded, 2);
    assert_eq!(cache.stats().manifest_seeded, 2);
    assert!(cache.is_manifest_seeded(&desc(1, 2)));
    cache.mark_materialised(&desc(1, 2));
    assert!(!cache.is_manifest_seeded(&desc(1, 2)));
}
