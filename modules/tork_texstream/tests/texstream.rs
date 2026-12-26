use tork_texstream::*;

fn tex(id: u64, size: u32) -> TextureDesc {
    TextureDesc::new(id, size, size, TextureFormat::Rgba8)
}

#[test]
fn mip_chain_sizes_are_exact() {
    let d = tex(1, 256);
    assert_eq!(d.levels(), 9); // 256..1
    assert_eq!(d.mip_dimensions(0), (256, 256));
    assert_eq!(d.mip_dimensions(8), (1, 1));
    assert_eq!(d.mip_bytes(0), 256 * 256 * 4);
    assert_eq!(d.mip_bytes(1), 128 * 128 * 4);
    // Full chain is ~4/3 of the base level.
    assert!(d.chain_bytes() > d.mip_bytes(0));
    assert!(d.chain_bytes() < d.mip_bytes(0) * 4 / 3 + 1024);
    // Block formats round up to 4x4 blocks: BC7 6x6 -> 8x8 texels at 8bpp.
    let bc = TextureDesc::new(2, 6, 6, TextureFormat::Bc7);
    assert_eq!(bc.mip_bytes(0), 8 * 8);
    // Layers multiply.
    let mut cube = tex(3, 64);
    cube.layers = 6;
    assert_eq!(cube.mip_bytes(0), 64 * 64 * 4 * 6);
}

#[test]
fn desired_mip_by_distance() {
    let d = tex(1, 1024); // 11 levels
    let policy = MipPolicy { base_distance_m: 8.0, bias: 0, min_level: 0 };
    let at = |dist: f32| desired_mip(&d, &Observation::new(1, dist), &policy);
    assert_eq!(at(0.0), 0);
    assert_eq!(at(8.0), 0, "at base distance: full res");
    assert_eq!(at(16.0), 1, "one doubling: one mip coarser");
    assert_eq!(at(32.0), 2);
    assert_eq!(at(64.0), 3);
    assert_eq!(at(1.0e9), 10, "clamped to coarsest");
    // Monotonic non-decreasing with distance.
    let mut prev = 0;
    for dist in [1.0, 4.0, 9.0, 20.0, 50.0, 200.0, 5000.0] {
        let m = at(dist);
        assert!(m >= prev);
        prev = m;
    }
    // Bias and min_level.
    let sharp = MipPolicy { bias: -1, ..policy };
    assert_eq!(desired_mip(&d, &Observation::new(1, 32.0), &sharp), 1);
    let capped = MipPolicy { min_level: 2, ..policy };
    assert_eq!(desired_mip(&d, &Observation::new(1, 1.0), &capped), 2);
}

#[test]
fn desired_mip_by_coverage_and_world_size() {
    let d = tex(1, 1024);
    let policy = MipPolicy::default();
    // Full screen coverage wants mip 0 even from far away (finer wins).
    let obs = Observation::with_coverage(1, 500.0, 1.0);
    assert_eq!(desired_mip(&d, &obs, &policy), 0);
    // Quarter screen: sqrt(0.25)=0.5 -> mip 1.
    assert_eq!(mip_for_coverage(0.25), 1);
    assert_eq!(mip_for_coverage(1.0), 0);
    // A texture spread over a 64 m cliff stays sharp 64x further.
    let mut cliff = tex(2, 1024);
    cliff.world_size_m = 64.0;
    let near_prop = desired_mip(&d, &Observation::new(1, 64.0), &policy);
    let cliff_at_same = desired_mip(&cliff, &Observation::new(2, 64.0), &policy);
    assert!(cliff_at_same < near_prop);
}

#[test]
fn registration_anchors_coarsest_mip() {
    let mut mgr = TextureStreamManager::new(1 << 30);
    mgr.register(tex(1, 256)).unwrap();
    assert!(mgr.is_resident(1, 8).unwrap());
    assert!(!mgr.is_resident(1, 0).unwrap());
    assert_eq!(mgr.best_resident_level(1).unwrap(), Some(8));
    assert!(matches!(
        mgr.register(tex(1, 256)),
        Err(TexStreamError::DuplicateTexture(1))
    ));
    assert!(matches!(mgr.desired_level(99), Err(TexStreamError::UnknownTexture(99))));
}

#[test]
fn update_enqueues_missing_tail_and_completion_updates_residency() {
    let mut mgr = TextureStreamManager::new(1 << 30);
    mgr.register(tex(1, 256)).unwrap(); // 9 levels, level 8 resident
    let report = mgr.update(&[Observation::new(1, 1.0)]); // wants mip 0
    assert_eq!(mgr.desired_level(1).unwrap(), 0);
    assert_eq!(report.enqueued, 8, "levels 0..=7 missing");
    // Re-observing does not duplicate requests.
    let report2 = mgr.update(&[Observation::new(1, 1.0)]);
    assert_eq!(report2.enqueued, 0);
    assert_eq!(mgr.stats().queued_requests, 8);

    let requests = mgr.poll_requests(100, None);
    assert_eq!(requests.len(), 8);
    assert_eq!(mgr.stats().in_flight_requests, 8);
    for req in &requests {
        mgr.complete_request(req.texture, req.level, true).unwrap();
    }
    assert_eq!(mgr.best_resident_level(1).unwrap(), Some(0));
    assert_eq!(mgr.resident_levels(1).unwrap().len(), 9);
    let stats = mgr.stats();
    assert_eq!(stats.completed_requests, 8);
    assert_eq!(stats.textures_at_desired, 1);
    assert_eq!(stats.resident_bytes, tex(1, 256).chain_bytes());
    assert_eq!(mgr.poll_completions().len(), 8);
    assert!(mgr.poll_completions().is_empty(), "completions drain once");
}

#[test]
fn failed_completion_does_not_mark_resident() {
    let mut mgr = TextureStreamManager::new(1 << 30);
    mgr.register(tex(1, 64)).unwrap();
    mgr.update(&[Observation::new(1, 1.0)]);
    let req = mgr.poll_requests(1, None)[0];
    mgr.complete_request(req.texture, req.level, false).unwrap();
    assert!(!mgr.is_resident(1, req.level).unwrap());
    assert_eq!(mgr.stats().failed_requests, 1);
    // Completing something not in flight is an error.
    assert!(matches!(
        mgr.complete_request(1, req.level, true),
        Err(TexStreamError::NotInFlight { .. })
    ));
}

#[test]
fn request_priority_orders_by_coverage_then_distance() {
    let mut mgr = TextureStreamManager::new(1 << 30);
    mgr.register(tex(1, 256)).unwrap();
    mgr.register(tex(2, 256)).unwrap();
    mgr.register(tex(3, 256)).unwrap();
    mgr.update(&[
        Observation::with_coverage(1, 4.0, 0.01), // small on screen
        Observation::with_coverage(2, 4.0, 0.80), // fills screen
        Observation::with_coverage(3, 4.0, 0.20),
    ]);
    let queued = mgr.queued_requests();
    assert_eq!(queued[0].texture, 2, "highest coverage first");
    // All of texture 2's requests precede texture 3's, which precede 1's.
    let first_of = |id: u64| queued.iter().position(|r| r.texture == id).unwrap();
    let last_of = |id: u64| queued.iter().rposition(|r| r.texture == id).unwrap();
    assert!(last_of(2) < first_of(3));
    assert!(last_of(3) < first_of(1));
    // Within a texture, coarser mips drain before finer ones.
    let tex2_levels: Vec<u32> =
        queued.iter().filter(|r| r.texture == 2).map(|r| r.level).collect();
    let mut sorted_desc = tex2_levels.clone();
    sorted_desc.sort_unstable_by(|a, b| b.cmp(a));
    assert_eq!(tex2_levels, sorted_desc);
    // poll_requests honours the same order and the item cap.
    let polled = mgr.poll_requests(2, None);
    assert_eq!(polled.len(), 2);
    assert!(polled.iter().all(|r| r.texture == 2));
}

#[test]
fn poll_requests_respects_byte_budget() {
    let mut mgr = TextureStreamManager::new(1 << 30);
    mgr.register(tex(1, 256)).unwrap();
    mgr.update(&[Observation::new(1, 1.0)]);
    // Budget smaller than mip 0 but enough for the coarse tail.
    let budget = tex(1, 256).mip_bytes(1);
    let polled = mgr.poll_requests(100, Some(budget));
    let total: u64 = polled.iter().map(|r| r.bytes).sum();
    assert!(total <= budget);
    assert!(polled.iter().all(|r| r.level != 0), "oversized mip 0 skipped");
}

#[test]
fn budget_eviction_is_lru_and_protects_anchors_and_pinned() {
    // Two 256x256 RGBA8 textures; budget fits roughly one full chain.
    let chain = tex(1, 256).chain_bytes();
    let mut mgr = TextureStreamManager::new(chain + 4096);
    mgr.register(tex(1, 256)).unwrap();
    mgr.register(tex(2, 256)).unwrap();
    // Load texture 1 fully.
    mgr.update(&[Observation::new(1, 1.0)]);
    for req in mgr.poll_requests(100, None) {
        mgr.complete_request(req.texture, req.level, true).unwrap();
    }
    assert_eq!(mgr.best_resident_level(1).unwrap(), Some(0));
    // Now texture 2 comes close; loading it must evict texture 1's
    // least-recently-used fine mips, not its coarsest anchor.
    mgr.update(&[Observation::new(2, 1.0)]);
    for req in mgr.poll_requests(100, None) {
        mgr.complete_request(req.texture, req.level, true).unwrap();
    }
    let stats = mgr.stats();
    assert!(stats.evictions > 0);
    assert!(stats.resident_bytes <= stats.budget_bytes + stats.over_budget_bytes);
    assert!(mgr.is_resident(1, 8).unwrap(), "coarsest anchor never evicted");
    assert!(mgr.is_resident(2, 8).unwrap());
    assert!(
        mgr.best_resident_level(1).unwrap().unwrap() > 0,
        "texture 1 lost fine mips to make room"
    );
}

#[test]
fn eviction_prefers_unwanted_mips_over_wanted() {
    let mut mgr = TextureStreamManager::new(1 << 30);
    mgr.register(tex(1, 256)).unwrap();
    mgr.register(tex(2, 256)).unwrap();
    // Both fully resident.
    for id in [1, 2] {
        for level in 0..9 {
            mgr.mark_resident(id, level).unwrap();
        }
    }
    // Texture 1 moves far away (desired coarsens), texture 2 stays near.
    mgr.update(&[Observation::new(1, 4096.0), Observation::new(2, 1.0)]);
    assert!(mgr.desired_level(1).unwrap() >= 5);
    // Shrink budget by exactly mip 0 of one texture.
    let report = mgr.set_budget(mgr.resident_bytes() - tex(1, 256).mip_bytes(0));
    assert_eq!(report.evicted.len(), 1);
    assert_eq!(report.evicted[0].0, 1, "unwanted mip evicted first");
    assert_eq!(report.evicted[0].1, 0);
    assert!(mgr.is_resident(2, 0).unwrap());
}

#[test]
fn pinned_texture_survives_and_overage_is_reported() {
    let mut mgr = TextureStreamManager::new(1024); // tiny budget
    let mut pinned = tex(1, 256);
    pinned.pinned = true;
    mgr.register(pinned).unwrap();
    mgr.mark_resident(1, 0).unwrap();
    let report = mgr.enforce_budget();
    assert!(report.evicted.is_empty());
    assert!(report.over_budget_bytes > 0, "overage reported, not hidden");
    assert!(mgr.is_resident(1, 0).unwrap());
}

#[test]
fn unregister_frees_bytes_and_cancels_requests() {
    let mut mgr = TextureStreamManager::new(1 << 30);
    mgr.register(tex(1, 256)).unwrap();
    mgr.update(&[Observation::new(1, 1.0)]);
    assert!(mgr.stats().queued_requests > 0);
    let freed = mgr.unregister(1).unwrap();
    assert_eq!(freed, tex(1, 256).mip_bytes(8));
    assert_eq!(mgr.resident_bytes(), 0);
    assert_eq!(mgr.stats().queued_requests, 0);
    assert!(mgr.unregister(1).is_err());
}

#[test]
fn unknown_observations_are_counted_not_fatal() {
    let mut mgr = TextureStreamManager::new(1 << 30);
    let report = mgr.update(&[Observation::new(42, 1.0)]);
    assert_eq!(report.unknown, 1);
    assert_eq!(report.observed, 0);
}
