use tork_foliage::growth::*;

#[test]
fn lsystem_rewrite_is_deterministic_and_grows() {
    let system = LSystem::tree(4);
    let a = system.rewrite(42).unwrap();
    let b = system.rewrite(42).unwrap();
    assert_eq!(a, b);
    assert!(a.len() > 200);
    assert!(a.contains('F') && a.contains('['));
    let other = system.rewrite(43).unwrap();
    assert_ne!(a, other, "different seed should change stochastic choices");
}

#[test]
fn lsystem_turtle_builds_a_tree_with_leaves() {
    let program = LSystem::tree(4).rewrite(7).unwrap();
    let skeleton = interpret_lsystem(&program, &TurtleParams::default(), 7).unwrap();
    assert!(skeleton.nodes.len() > 50);
    assert!(!skeleton.leaves.is_empty());
    assert!(skeleton.height() > 0.5);
    // Parent indices always precede children.
    for (i, node) in skeleton.nodes.iter().enumerate() {
        if let Some(p) = node.parent {
            assert!(p < i);
        }
    }
    // Deterministic.
    let again = interpret_lsystem(&program, &TurtleParams::default(), 7).unwrap();
    assert_eq!(skeleton, again);
}

#[test]
fn space_colonization_reaches_crown_and_pipe_model_tapers() {
    let params = ColonizationParams {
        attraction_points: 500,
        ..ColonizationParams::default()
    };
    let skeleton = grow_space_colonization(&params, 99).unwrap();
    assert!(skeleton.nodes.len() > 80, "nodes: {}", skeleton.nodes.len());
    assert!(
        skeleton.height() > params.crown_center[1],
        "should reach into the crown: height {}",
        skeleton.height()
    );
    assert!(!skeleton.leaves.is_empty());
    // Trunk radius exceeds tip radius (pipe model).
    let trunk = skeleton.nodes[0].radius;
    assert!(trunk > params.tip_radius * 1.5, "trunk radius {trunk}");
    // Deterministic for the seed.
    let again = grow_space_colonization(&params, 99).unwrap();
    assert_eq!(skeleton, again);
    let other = grow_space_colonization(&params, 100).unwrap();
    assert_ne!(skeleton.nodes.len(), 0);
    assert_ne!(
        skeleton.nodes[10].position, other.nodes[10].position,
        "different seed, different tree"
    );
}

#[test]
fn branch_mesh_is_valid_geometry() {
    let program = LSystem::tree(3).rewrite(3).unwrap();
    let skeleton = interpret_lsystem(&program, &TurtleParams::default(), 3).unwrap();
    let mesh = build_branch_mesh(&skeleton, 6).unwrap();
    assert_eq!(mesh.positions.len(), mesh.normals.len());
    assert_eq!(mesh.positions.len(), mesh.uvs.len());
    assert!(!mesh.indices.is_empty());
    assert_eq!(mesh.indices.len() % 3, 0);
    let max_index = *mesh.indices.iter().max().unwrap() as usize;
    assert!(max_index < mesh.positions.len());
    for n in &mesh.normals {
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        assert!((l - 1.0).abs() < 1e-4);
    }
    assert!(build_branch_mesh(&skeleton, 2).is_err());
}

#[test]
fn growth_rejects_bad_parameters() {
    let bad = ColonizationParams {
        pipe_exponent: 5.0,
        ..ColonizationParams::default()
    };
    assert!(grow_space_colonization(&bad, 1).is_err());
    let bad_turtle = TurtleParams {
        step_length: -1.0,
        ..TurtleParams::default()
    };
    assert!(interpret_lsystem("F", &bad_turtle, 1).is_err());
    let runaway = LSystem {
        axiom: "F".into(),
        productions: vec![Production {
            symbol: 'F',
            replacement: "FFFFFFFFFF".into(),
            weight: 1.0,
        }],
        iterations: 10,
        max_symbols: 1000,
    };
    assert_eq!(runaway.rewrite(1), Err(GrowthError::TooLarge));
}
