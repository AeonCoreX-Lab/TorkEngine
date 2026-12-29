//! Cluster-LOD hierarchy / cut / hysteresis contract tests.

use tork_meshlet::{
    build_meshlets, node_screen_error_px, plan_cluster_hierarchy, select_cluster_cut,
    validate_hierarchy, BuildOptions, ClusterLodError, ClusterLodNode, ClusterLodSelector,
    ClusterView, Frustum,
};

fn node(
    parent: Option<u32>,
    center: [f32; 3],
    radius: f32,
    error: f32,
    tris: u32,
    level: u32,
) -> ClusterLodNode {
    ClusterLodNode {
        parent,
        center,
        radius,
        geometric_error_m: error,
        triangle_count: tris,
        level,
    }
}

/// Two leaves under one parent, root at index 2.
fn simple_hierarchy() -> Vec<ClusterLodNode> {
    vec![
        node(Some(2), [-1.0, 0.0, 0.0], 1.0, 0.0, 100, 0),
        node(Some(2), [1.0, 0.0, 0.0], 1.0, 0.0, 100, 0),
        node(None, [0.0, 0.0, 0.0], 2.0, 0.2, 60, 1),
    ]
}

#[test]
fn validation_accepts_good_and_rejects_bad_hierarchies() {
    assert_eq!(validate_hierarchy(&simple_hierarchy()), Ok(()));
    assert_eq!(validate_hierarchy(&[]), Err(ClusterLodError::Empty));

    let mut bad = simple_hierarchy();
    bad[2].geometric_error_m = -0.1;
    assert!(matches!(
        validate_hierarchy(&bad),
        Err(ClusterLodError::BadError { .. })
    ));

    // Parent error below child breaks monotonicity.
    let mut bad = simple_hierarchy();
    bad[0].geometric_error_m = 0.0;
    bad[0].level = 1;
    bad[2].level = 2;
    bad[2].geometric_error_m = 0.0;
    // leaf-error rule does not apply (level 1); parent 0 < child
    // needs child error > 0:
    bad[0].geometric_error_m = 0.5;
    assert!(matches!(
        validate_hierarchy(&bad),
        Err(ClusterLodError::ErrorNotMonotone { .. })
    ));

    // Parent before child (cycle-enabling order) rejected.
    let bad = vec![
        node(None, [0.0; 3], 2.0, 0.2, 60, 1),
        node(Some(0), [0.0; 3], 1.0, 0.0, 100, 0),
    ];
    assert!(matches!(
        validate_hierarchy(&bad),
        Err(ClusterLodError::ParentNotAfterChild { .. })
    ));

    // Leaf with error is not original geometry.
    let mut bad = simple_hierarchy();
    bad[0].geometric_error_m = 0.1;
    assert!(matches!(
        validate_hierarchy(&bad),
        Err(ClusterLodError::LeafErrorNonZero { .. })
    ));
}

#[test]
fn cut_selects_parent_far_and_leaves_near_within_budget() {
    let nodes = simple_hierarchy();
    let view = ClusterView::default();
    // Far camera: parent error 0.2m at ~200m = 0.94px <= 1.5.
    let cut = select_cluster_cut(&nodes, [0.0, 0.0, 200.0], &view, 1.5, None);
    assert_eq!(cut.selected, vec![2]);
    assert_eq!(cut.triangle_count, 60);
    assert!(cut.max_error_px <= 1.5);

    // Near camera: parent error too big, leaves drawn.
    let cut = select_cluster_cut(&nodes, [0.0, 0.0, 10.0], &view, 1.5, None);
    assert_eq!(cut.selected, vec![0, 1]);
    assert_eq!(cut.triangle_count, 200);
    assert_eq!(cut.max_error_px, 0.0, "leaves have no error");
}

#[test]
fn cut_is_a_cut_and_respects_budget_on_planned_hierarchy() {
    // Grid mesh -> meshlets -> planned hierarchy.
    let (indices, positions) = grid_mesh(24);
    let set = build_meshlets(&indices, &positions, BuildOptions::default()).unwrap();
    assert!(
        set.meshlets.len() > 4,
        "need several meshlets, got {}",
        set.meshlets.len()
    );
    let nodes = plan_cluster_hierarchy(&set, 4, 6);
    assert_eq!(validate_hierarchy(&nodes), Ok(()));

    let view = ClusterView::default();
    for dist in [5.0f32, 20.0, 60.0, 200.0, 800.0] {
        let camera = [12.0, 12.0, dist];
        let cut = select_cluster_cut(&nodes, camera, &view, 1.5, None);
        assert!(!cut.selected.is_empty());
        assert!(
            cut.max_error_px <= 1.5 + 1e-6,
            "dist={dist} max_error={}",
            cut.max_error_px
        );
        // Cut property: no selected node is an ancestor of
        // another selected node.
        let selected: std::collections::HashSet<u32> = cut.selected.iter().copied().collect();
        for &s in &cut.selected {
            let mut p = nodes[s as usize].parent;
            while let Some(parent) = p {
                assert!(!selected.contains(&parent), "ancestor also selected");
                p = nodes[parent as usize].parent;
            }
        }
        // Every leaf is covered by exactly one selected ancestor
        // (or itself).
        for (i, n) in nodes.iter().enumerate() {
            if n.is_leaf() {
                let mut cur = Some(i as u32);
                let mut hits = 0;
                while let Some(c) = cur {
                    if selected.contains(&c) {
                        hits += 1;
                    }
                    cur = nodes[c as usize].parent;
                }
                assert_eq!(hits, 1, "leaf {i} covered {hits} times at dist {dist}");
            }
        }
    }
    // Farther camera never draws more triangles than nearer.
    let near = select_cluster_cut(&nodes, [12.0, 12.0, 10.0], &view, 1.5, None);
    let far = select_cluster_cut(&nodes, [12.0, 12.0, 4000.0], &view, 1.5, None);
    assert!(far.triangle_count <= near.triangle_count);
    assert!(far.selected.len() < near.selected.len());
}

#[test]
fn planner_bounds_contain_children_and_triangles_sum() {
    let (indices, positions) = grid_mesh(16);
    let set = build_meshlets(&indices, &positions, BuildOptions::default()).unwrap();
    let leaf_tris: u32 = set.meshlets.iter().map(|m| m.triangle_count).sum();
    let nodes = plan_cluster_hierarchy(&set, 4, 6);
    // Roots' triangle counts sum to the leaf total (forest ok).
    let root_tris: u32 = nodes
        .iter()
        .filter(|n| n.parent.is_none())
        .map(|n| n.triangle_count)
        .sum();
    assert_eq!(root_tris, leaf_tris);
    // Parent sphere contains every child sphere; error monotone
    // (also validation-checked, asserted geometrically here).
    for n in &nodes {
        if let Some(p) = n.parent {
            let parent = &nodes[p as usize];
            let d = dist(n.center, parent.center);
            assert!(d + n.radius <= parent.radius + 1e-4);
            assert!(parent.geometric_error_m >= n.geometric_error_m);
        }
    }
    // Deterministic: same input, same hierarchy.
    assert_eq!(nodes, plan_cluster_hierarchy(&set, 4, 6));
}

#[test]
fn frustum_prunes_whole_subtrees() {
    let nodes = simple_hierarchy();
    let view = ClusterView::default();
    // Frustum that excludes everything (plane x + (-100) >= 0
    // fails for all centres near origin... use normal +x, d=-100:
    // distance = x-100 < -radius).
    let plane = tork_meshlet::Plane::new([1.0, 0.0, 0.0], -100.0);
    let frustum = Frustum { planes: [plane; 6] };
    let cut = select_cluster_cut(&nodes, [0.0, 0.0, 200.0], &view, 1.5, Some(&frustum));
    assert!(cut.selected.is_empty());
    assert_eq!(cut.frustum_pruned, 1, "root pruned, children never visited");

    let cut = select_cluster_cut(
        &nodes,
        [0.0, 0.0, 200.0],
        &view,
        1.5,
        Some(&Frustum::unbounded()),
    );
    assert_eq!(cut.selected, vec![2]);
    assert_eq!(cut.frustum_pruned, 0);
}

#[test]
fn selector_hysteresis_stops_level_popping() {
    let nodes = simple_hierarchy();
    let view = ClusterView::default();
    let mut sel = ClusterLodSelector::new(nodes.len(), 0.25);
    // Parent error px = 0.2*935/(d-2). Budget 1.5 crossing at
    // d ~= 126.7. Band: expand >1.875px (d<101.7), collapse
    // <1.125px (d>168.2).
    let far = sel.update(&nodes, [0.0, 0.0, 300.0], &view, 1.5, None);
    assert_eq!(far.selected, vec![2]);
    // Hover inside the band around the raw crossing: sticks.
    for d in [110.0, 140.0, 120.0, 150.0] {
        let cut = sel.update(&nodes, [0.0, 0.0, d], &view, 1.5, None);
        assert_eq!(cut.selected, vec![2], "d={d} must not pop to leaves");
        assert!(cut.max_error_px <= 1.5 * 1.25 + 1e-6);
    }
    // Clearly near: expands to leaves.
    let near = sel.update(&nodes, [0.0, 0.0, 50.0], &view, 1.5, None);
    assert_eq!(near.selected, vec![0, 1]);
    // Hover in band again: sticks at leaves.
    for d in [140.0, 120.0, 160.0] {
        let cut = sel.update(&nodes, [0.0, 0.0, d], &view, 1.5, None);
        assert_eq!(cut.selected, vec![0, 1], "d={d} must not pop to parent");
    }
    // Clearly far: collapses.
    let far = sel.update(&nodes, [0.0, 0.0, 300.0], &view, 1.5, None);
    assert_eq!(far.selected, vec![2]);
}

#[test]
fn screen_error_matches_far_impostor_formula() {
    // Same numbers as tork_crowdvat::far_impostor test: 0.1m at
    // 100m, 1080p/60deg = ~0.935px. Node radius 0 so near-side
    // distance equals centre distance.
    let view = ClusterView::default();
    let n = node(None, [0.0, 0.0, 0.0], 0.0, 0.1, 10, 1);
    let px = node_screen_error_px(&n, [0.0, 0.0, 100.0], &view);
    assert!((px - 0.935).abs() < 0.01, "px={px}");
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// Flat grid mesh, `n` x `n` quads, 1m spacing.
fn grid_mesh(n: usize) -> (Vec<u32>, Vec<[f32; 3]>) {
    let mut positions = Vec::new();
    for y in 0..=n {
        for x in 0..=n {
            positions.push([x as f32, y as f32, 0.0]);
        }
    }
    let mut indices = Vec::new();
    let w = (n + 1) as u32;
    for y in 0..n as u32 {
        for x in 0..n as u32 {
            let a = y * w + x;
            let b = a + 1;
            let c = a + w;
            let d = c + 1;
            indices.extend_from_slice(&[a, b, c, b, d, c]);
        }
    }
    (indices, positions)
}
