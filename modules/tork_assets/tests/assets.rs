use std::collections::HashMap;
use tork_assets::{content_hash, Asset, AssetGraph, GraphError};

fn asset(path: &str, deps: &[&str]) -> Asset {
    Asset {
        path: path.into(),
        kind: "test".into(),
        hash: content_hash(path.as_bytes()),
        deps: deps.iter().map(|s| s.to_string()).collect(),
    }
}

fn zoo_graph() -> AssetGraph {
    let mut g = AssetGraph::new();
    g.register(asset("textures/lion.png", &[]));
    g.register(asset("materials/lion.mat", &["textures/lion.png"]));
    g.register(asset("meshes/lion.glb", &["materials/lion.mat"]));
    g.register(asset("prefabs/lion.prefab", &["meshes/lion.glb", "data/lion.blk"]));
    g.register(asset("data/lion.blk", &[]));
    g.register(asset("textures/grass.png", &[]));
    g
}

#[test]
fn cook_order_dependencies_first() {
    let g = zoo_graph();
    let order = g.cook_order().unwrap();
    let pos = |p: &str| order.iter().position(|x| x == p).unwrap();
    assert!(pos("textures/lion.png") < pos("materials/lion.mat"));
    assert!(pos("materials/lion.mat") < pos("meshes/lion.glb"));
    assert!(pos("meshes/lion.glb") < pos("prefabs/lion.prefab"));
    assert!(pos("data/lion.blk") < pos("prefabs/lion.prefab"));
    assert_eq!(order.len(), 6);
}

#[test]
fn affected_is_transitive_dependents_only() {
    let g = zoo_graph();
    let hit = g.affected(&["textures/lion.png"]).unwrap();
    assert_eq!(hit, vec![
        "textures/lion.png", "materials/lion.mat",
        "meshes/lion.glb", "prefabs/lion.prefab",
    ]);
    // Unrelated asset recooks alone.
    assert_eq!(g.affected(&["textures/grass.png"]).unwrap(),
               vec!["textures/grass.png"]);
}

#[test]
fn missing_and_cycle_errors() {
    let mut g = AssetGraph::new();
    g.register(asset("a", &["ghost"]));
    assert!(matches!(g.cook_order(), Err(GraphError::MissingDependency { .. })));
    let mut g = AssetGraph::new();
    g.register(asset("a", &["b"]));
    g.register(asset("b", &["a"]));
    assert!(matches!(g.cook_order(), Err(GraphError::Cycle(_))));
}

#[test]
fn scan_changes_detects_edits() {
    let mut g = zoo_graph();
    let mut current: HashMap<String, u64> = HashMap::new();
    current.insert("textures/lion.png".into(), content_hash(b"new pixels"));
    current.insert("data/lion.blk".into(), content_hash(b"data/lion.blk"));
    let changed = g.scan_changes(&current);
    assert_eq!(changed, vec!["textures/lion.png".to_string()]);
    // Second scan: no changes.
    assert!(g.scan_changes(&current).is_empty());
}
