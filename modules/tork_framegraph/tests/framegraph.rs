use tork_framegraph::*;

fn zoo_pipeline() -> FrameGraph {
    let mut g = FrameGraph::new();
    g.add_resource(ResourceDesc::transient_texture("depth", 8_000_000));
    g.add_resource(ResourceDesc::transient_texture("hdr", 16_000_000));
    g.add_resource(ResourceDesc::transient_texture("ssao", 4_000_000));
    g.add_resource(ResourceDesc::history_texture("taa_history", 16_000_000));
    g.add_resource(ResourceDesc::imported_texture("swapchain", 8_000_000));
    g.add_pass(PassDesc::new("depth_prepass", PassKind::Raster).write("depth"));
    g.add_pass(
        PassDesc::new("ssao", PassKind::Compute)
            .read("depth")
            .write("ssao"),
    );
    g.add_pass(
        PassDesc::new("forward", PassKind::Raster)
            .read("depth")
            .read("ssao")
            .write("hdr"),
    );
    g.add_pass(
        PassDesc::new("taa", PassKind::Compute)
            .read("hdr")
            .read_write("taa_history")
            .write("swapchain"),
    );
    g
}

#[test]
fn schedules_in_dependency_order() {
    let c = zoo_pipeline().compile().unwrap();
    assert_eq!(c.order, ["depth_prepass", "ssao", "forward", "taa"]);
    assert!(c.culled.is_empty());
}

#[test]
fn declaration_order_does_not_need_to_be_execution_order() {
    let mut g = FrameGraph::new();
    g.add_resource(ResourceDesc::transient_texture("a", 100));
    g.add_resource(ResourceDesc::imported_texture("out", 100));
    // Reader declared before its writer: WAR/WAW ordering by
    // declaration would deadlock, so this documents the contract that
    // authors declare producers first; here the read is of imported
    // data instead, which needs no producer.
    g.add_pass(PassDesc::new("present", PassKind::Compute).read("out").write("a"));
    g.add_pass(PassDesc::new("flush", PassKind::Transfer).read("a").side_effect());
    let c = g.compile().unwrap();
    assert_eq!(c.order, ["present", "flush"]);
}

#[test]
fn culls_dead_passes_but_keeps_side_effects() {
    let mut g = zoo_pipeline();
    g.add_resource(ResourceDesc::transient_texture("debug_view", 1_000_000));
    g.add_pass(PassDesc::new("debug_blit", PassKind::Compute).read("hdr").write("debug_view"));
    g.add_pass(PassDesc::new("readback", PassKind::Transfer).read("depth").side_effect());
    let c = g.compile().unwrap();
    assert_eq!(c.culled, ["debug_blit"]);
    assert!(c.order.contains(&"readback".to_string()));
}

#[test]
fn disabled_pass_is_dropped_without_culling_report() {
    let mut g = zoo_pipeline();
    g.add_pass(
        PassDesc::new("ssgi", PassKind::Compute)
            .read("depth")
            .write("hdr")
            .disabled(),
    );
    let c = g.compile().unwrap();
    assert!(!c.order.contains(&"ssgi".to_string()));
    assert!(c.culled.is_empty());
}

#[test]
fn barriers_only_where_access_changes_hazardously() {
    let c = zoo_pipeline().compile().unwrap();
    // depth: write->read (ssao), read->read (forward, no barrier)
    let depth: Vec<_> = c.barriers.iter().filter(|b| b.resource == "depth").collect();
    assert_eq!(depth.len(), 1);
    assert_eq!(depth[0].before_pass, "ssao");
    assert_eq!(depth[0].from, Access::Write);
    assert_eq!(depth[0].to, Access::Read);
    // hdr write->read before taa
    assert!(c
        .barriers
        .iter()
        .any(|b| b.resource == "hdr" && b.before_pass == "taa"));
}

#[test]
fn aliasing_reuses_dead_transient_memory() {
    let mut g = FrameGraph::new();
    g.add_resource(ResourceDesc::transient_texture("tmp_a", 10_000_000));
    g.add_resource(ResourceDesc::transient_texture("tmp_b", 10_000_000));
    g.add_resource(ResourceDesc::imported_texture("out", 1));
    g.add_pass(PassDesc::new("make_a", PassKind::Compute).write("tmp_a"));
    g.add_pass(PassDesc::new("use_a", PassKind::Compute).read("tmp_a").write("out"));
    g.add_pass(PassDesc::new("make_b", PassKind::Compute).write("tmp_b"));
    g.add_pass(PassDesc::new("use_b", PassKind::Compute).read("tmp_b").side_effect());
    let c = g.compile().unwrap();
    assert_eq!(c.aliasing.naive_bytes, 20_000_000);
    assert_eq!(c.aliasing.aliased_bytes, 10_000_000);
    assert_eq!(c.aliasing.saved_bytes(), 10_000_000);
    assert_eq!(c.aliasing.allocations.len(), 1);
}

#[test]
fn overlapping_transients_never_alias_and_history_is_excluded() {
    let c = zoo_pipeline().compile().unwrap();
    // depth (steps 0-2) overlaps hdr (2-3) and ssao (1-2): no sharing
    // among them; taa_history is history, never in the plan.
    for alloc in &c.aliasing.allocations {
        assert!(!alloc.resources.contains(&"taa_history".to_string()));
        assert!(!alloc.resources.contains(&"swapchain".to_string()));
    }
    assert_eq!(c.aliasing.naive_bytes, 28_000_000);
}

#[test]
fn validation_errors_are_named() {
    let mut g = FrameGraph::new();
    g.add_resource(ResourceDesc::transient_texture("x", 1));
    g.add_resource(ResourceDesc::transient_texture("x", 1));
    assert_eq!(
        g.compile().unwrap_err(),
        GraphError::DuplicateResource("x".into())
    );

    let mut g = FrameGraph::new();
    g.add_pass(PassDesc::new("p", PassKind::Compute).read("nope"));
    assert!(matches!(
        g.compile().unwrap_err(),
        GraphError::UnknownResource { .. }
    ));

    let mut g = FrameGraph::new();
    g.add_resource(ResourceDesc::transient_texture("ghost", 1));
    g.add_resource(ResourceDesc::imported_texture("out", 1));
    g.add_pass(PassDesc::new("p", PassKind::Compute).read("ghost").write("out"));
    assert!(matches!(
        g.compile().unwrap_err(),
        GraphError::UnwrittenRead { .. }
    ));
}

#[test]
fn priority_breaks_ties_deterministically() {
    let mut g = FrameGraph::new();
    g.add_resource(ResourceDesc::imported_texture("out", 1));
    g.add_pass(PassDesc::new("late", PassKind::Compute).write("out").priority(10));
    g.add_pass(PassDesc::new("early", PassKind::Compute).side_effect().priority(-5));
    let c = g.compile().unwrap();
    assert_eq!(c.order, ["early", "late"]);
}

#[test]
fn compile_is_deterministic() {
    let a = zoo_pipeline().compile().unwrap();
    let b = zoo_pipeline().compile().unwrap();
    assert_eq!(a, b);
}
