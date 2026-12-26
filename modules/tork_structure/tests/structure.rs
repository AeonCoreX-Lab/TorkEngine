use tork_structure::{evaluate, Node, Structure};

fn node(id: u32, mass: f32, anchored: bool, chunk: u32) -> Node {
    Node {
        id,
        mass_kg: mass,
        position: [0.0, id as f32, 0.0],
        anchored,
        chunk,
    }
}

/// Vertical tower: anchor 0, nodes 1..=n stacked, chunk per node.
fn tower(n: u32, mass: f32, strength: f32) -> Structure {
    let mut s = Structure::new();
    s.add_node(node(0, mass, true, 0));
    for i in 1..=n {
        s.add_node(node(i, mass, false, i));
        s.add_bond(i - 1, i, strength);
    }
    s
}

#[test]
fn strong_tower_is_stable() {
    let s = tower(10, 100.0, 1_000_000.0);
    let report = evaluate(&s);
    assert!(report.stable, "{report:?}");
    assert!(report.failing_chunks.is_empty());
    // Base bond carries the whole tower above it: highest ratio.
    let base = report.bond_stress.iter().min_by_key(|b| b.bond).unwrap();
    let top = report.bond_stress.iter().max_by_key(|b| b.bond).unwrap();
    assert!(base.load_n > top.load_n * 5.0, "base {} top {}", base.load_n, top.load_n);
}

#[test]
fn removing_anchor_collapses_everything() {
    let mut s = tower(6, 100.0, 1_000_000.0);
    s.remove_node(0);
    let report = evaluate(&s);
    assert!(!report.stable);
    assert_eq!(report.unsupported_nodes, vec![1, 2, 3, 4, 5, 6]);
    assert_eq!(report.failing_chunks, vec![1, 2, 3, 4, 5, 6]);
}

#[test]
fn overloaded_bond_cascades() {
    // Each node 100 kg (~981 N). Strength 2500 N holds ~2.5 nodes,
    // so the tower must shed its upper part.
    let mut s = tower(8, 100.0, 2500.0);
    let report = s.apply_collapse();
    assert!(!report.failed_bonds.is_empty());
    assert!(!report.unsupported_nodes.is_empty());
    // What remains must now be stable.
    let after = evaluate(&s);
    assert!(after.stable, "remaining structure stable: {after:?}");
    assert!(s.nodes.len() < 9);
}

#[test]
fn diamond_shares_load() {
    // Anchor 0; two mid nodes 1,2; top node 3 resting on both.
    // Top load splits evenly across the two upper bonds.
    let mut s = Structure::new();
    s.add_node(node(0, 0.0, true, 0));
    s.add_node(node(1, 0.0, false, 1));
    s.add_node(node(2, 0.0, false, 2));
    s.add_node(node(3, 200.0, false, 3));
    s.add_bond(0, 1, 1e9);
    s.add_bond(0, 2, 1e9);
    let b13 = s.add_bond(1, 3, 1e9);
    let b23 = s.add_bond(2, 3, 1e9);
    let report = evaluate(&s);
    assert!(report.stable);
    let load = |id| {
        report
            .bond_stress
            .iter()
            .find(|b| b.bond == id)
            .map(|b| b.load_n)
            .unwrap_or(0.0)
    };
    let expected = 200.0 * 9.81 / 2.0;
    assert!((load(b13) - expected).abs() < 1.0, "{} vs {expected}", load(b13));
    assert!((load(b23) - expected).abs() < 1.0);
}

#[test]
fn cutting_one_leg_redistributes_then_fails() {
    // Two legs each strong enough for half the top load but not all.
    let build = || {
        let mut s = Structure::new();
        s.add_node(node(0, 0.0, true, 0));
        s.add_node(node(1, 0.0, false, 1));
        s.add_node(node(2, 0.0, false, 2));
        s.add_node(node(3, 200.0, false, 3));
        s.add_bond(0, 1, 1e9);
        s.add_bond(0, 2, 1e9);
        s.add_bond(1, 3, 1200.0); // half load = 981 N: ok
        s.add_bond(2, 3, 1200.0);
        s
    };
    assert!(evaluate(&build()).stable);
    let mut cut = build();
    // Remove leg node 1: remaining bond takes 1962 N > 1200, fails,
    // top node becomes unsupported.
    cut.remove_node(1);
    let report = evaluate(&cut);
    assert!(!report.stable);
    assert_eq!(report.unsupported_nodes, vec![3]);
    assert!(report.failing_chunks.contains(&3));
}

#[test]
fn deterministic_ordering() {
    let s = tower(12, 150.0, 3000.0);
    let a = evaluate(&s);
    let b = evaluate(&s);
    assert_eq!(a.failed_bonds, b.failed_bonds);
    assert_eq!(a.unsupported_nodes, b.unsupported_nodes);
    assert_eq!(a.failing_chunks, b.failing_chunks);
    // Failing chunks sorted + unique.
    let mut sorted = a.failing_chunks.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(a.failing_chunks, sorted);
}

#[test]
fn anchored_node_never_unsupported() {
    let mut s = Structure::new();
    s.add_node(node(0, 500.0, true, 7));
    s.add_node(node(1, 500.0, false, 8)); // no bond at all
    let report = evaluate(&s);
    assert_eq!(report.unsupported_nodes, vec![1]);
    assert_eq!(report.failing_chunks, vec![8]);
}

#[test]
fn bridge_span_supported_from_both_ends() {
    // Anchors at both ends, deck nodes between: all supported,
    // middle node load splits toward both anchors.
    let mut s = Structure::new();
    s.add_node(node(0, 0.0, true, 0));
    for i in 1..=5u32 {
        s.add_node(node(i, 100.0, false, i));
    }
    s.add_node(node(6, 0.0, true, 6));
    for i in 0..6u32 {
        s.add_bond(i, i + 1, 1e9);
    }
    let report = evaluate(&s);
    assert!(report.stable, "{report:?}");
}
