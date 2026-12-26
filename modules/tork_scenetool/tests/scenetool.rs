use tork_scenetool::summary::{diff_summary, lock_summary};
use tork_scenetool::{
    diff_scenes, parse_scene, AssetLockTable, LockError, Value,
};

const LEVEL: &str = "\
# level 1
node Root type=Node3D
  node Player type=CharacterBody3D health=100 position=0,1,0 name=\"Nahid Hasan\"
    node Camera type=Camera3D fov=75.0
  node Sun type=DirectionalLight3D energy=1.2 visible=true
";

// ---- parsing ----

#[test]
fn parse_tree_and_typed_values() {
    let scene = parse_scene(LEVEL).unwrap();
    assert_eq!(scene.root.name, "Root");
    assert_eq!(scene.node_count(), 4);
    let player = scene.node_at("/Root/Player").unwrap();
    assert_eq!(player.properties["health"], Value::Int(100));
    assert_eq!(player.properties["position"], Value::Str("0,1,0".into()));
    assert_eq!(
        player.properties["name"],
        Value::Str("Nahid Hasan".into())
    );
    let camera = scene.node_at("/Root/Player/Camera").unwrap();
    assert_eq!(camera.properties["fov"], Value::Float(75.0));
    let sun = scene.node_at("/Root/Sun").unwrap();
    assert_eq!(sun.properties["visible"], Value::Bool(true));
    assert_eq!(sun.properties["energy"], Value::Float(1.2));
    assert!(scene.node_at("/Root/Nope").is_none());
    assert!(scene.node_at("/Other").is_none());
}

#[test]
fn value_typing_rules() {
    assert_eq!(Value::parse_bare("true"), Value::Bool(true));
    assert_eq!(Value::parse_bare("-42"), Value::Int(-42));
    assert_eq!(Value::parse_bare("1.00"), Value::Float(1.0));
    assert_eq!(Value::parse_bare("1e3"), Value::Float(1000.0));
    // Version strings and NaN spellings stay strings.
    assert_eq!(Value::parse_bare("1.2.3"), Value::Str("1.2.3".into()));
    assert_eq!(Value::parse_bare("NaN"), Value::Str("NaN".into()));
    assert_eq!(Value::parse_bare("Node3D"), Value::Str("Node3D".into()));
}

#[test]
fn round_trip_text() {
    let scene = parse_scene(LEVEL).unwrap();
    let text = scene.to_text();
    let reparsed = parse_scene(&text).unwrap();
    assert_eq!(scene, reparsed);
    // String that looks like a number survives quoting.
    let scene = parse_scene("node Root label=\"100\" mode=\"true\"\n").unwrap();
    let reparsed = parse_scene(&scene.to_text()).unwrap();
    assert_eq!(scene, reparsed);
}

#[test]
fn parse_errors_have_line_numbers() {
    // Tab indentation.
    let e = parse_scene("node Root\n\tnode Child\n").unwrap_err();
    assert_eq!(e.line, 2);
    // Odd indentation.
    assert_eq!(parse_scene("node Root\n   node Child\n").unwrap_err().line, 2);
    // Indentation jump.
    assert!(parse_scene("node Root\n    node Deep\n").is_err());
    // Two roots.
    assert_eq!(parse_scene("node A\nnode B\n").unwrap_err().line, 2);
    // Duplicate sibling.
    let e = parse_scene("node Root\n  node A\n  node A\n").unwrap_err();
    assert_eq!(e.line, 3);
    assert!(e.message.contains("duplicate"));
    // Duplicate property.
    assert!(parse_scene("node Root x=1 x=2\n").is_err());
    // Missing value / unterminated quote / bad line / empty.
    assert!(parse_scene("node Root x=\n").is_err());
    assert!(parse_scene("node Root x=\"open\n").is_err());
    assert!(parse_scene("mesh Root\n").is_err());
    assert!(parse_scene("").is_err());
    assert!(parse_scene("# only a comment\n").is_err());
    // Invalid name (slash is the path separator).
    assert!(parse_scene("node Root/Child\n").is_err());
}

#[test]
fn flatten_paths_sorted() {
    let scene = parse_scene(LEVEL).unwrap();
    let paths: Vec<String> = scene.flatten().into_iter().map(|(p, _)| p).collect();
    assert_eq!(
        paths,
        vec!["/Root", "/Root/Player", "/Root/Player/Camera", "/Root/Sun"]
    );
}

// ---- diff ----

#[test]
fn diff_added_removed_changed() {
    let before = parse_scene(LEVEL).unwrap();
    let after = parse_scene(
        "\
node Root type=Node3D
  node Player type=CharacterBody3D health=80 position=0,1,0 mana=50
    node Camera type=Camera3D fov=75.00
  node Enemy type=CharacterBody3D health=50
    node Weapon damage=10
",
    )
    .unwrap();
    let diff = diff_scenes(&before, &after);
    // Added subtree lists every node.
    assert_eq!(diff.added, vec!["/Root/Enemy", "/Root/Enemy/Weapon"]);
    assert_eq!(diff.removed, vec!["/Root/Sun"]);
    // Player: health changed, name removed, mana added.
    // Camera fov 75.0 vs 75.00 is NOT a change.
    assert_eq!(diff.changed.len(), 1);
    let change = &diff.changed[0];
    assert_eq!(change.path, "/Root/Player");
    assert_eq!(change.properties.len(), 3);
    let health = change
        .properties
        .iter()
        .find(|p| p.key == "health")
        .unwrap();
    assert_eq!(health.old, Some(Value::Int(100)));
    assert_eq!(health.new, Some(Value::Int(80)));
    let mana = change.properties.iter().find(|p| p.key == "mana").unwrap();
    assert_eq!(mana.old, None);
    assert_eq!(mana.new, Some(Value::Int(50)));
    assert!(!diff.is_empty());
    assert_eq!(diff.property_change_count(), 3);
}

#[test]
fn diff_identical_and_rename() {
    let scene = parse_scene(LEVEL).unwrap();
    assert!(diff_scenes(&scene, &scene).is_empty());
    // Rename = remove + add (no stable IDs in the format).
    let renamed = parse_scene("node Root\n  node Hero health=100\n").unwrap();
    let original = parse_scene("node Root\n  node Player health=100\n").unwrap();
    let diff = diff_scenes(&original, &renamed);
    assert_eq!(diff.added, vec!["/Root/Hero"]);
    assert_eq!(diff.removed, vec!["/Root/Player"]);
    assert!(diff.changed.is_empty());
    // Int -> float is a real change.
    let a = parse_scene("node Root x=1\n").unwrap();
    let b = parse_scene("node Root x=1.0\n").unwrap();
    assert_eq!(diff_scenes(&a, &b).changed.len(), 1);
}

// ---- locks ----

#[test]
fn lock_acquire_conflict_release() {
    let mut table = AssetLockTable::new();
    assert_eq!(table.acquire("mesh/player.glb", "nahid", 100, None), Ok(None));
    // Someone else conflicts, holder named.
    assert_eq!(
        table.acquire("mesh/player.glb", "teammate", 110, None),
        Err(LockError::Conflict {
            asset: "mesh/player.glb".into(),
            holder: "nahid".into(),
        })
    );
    assert_eq!(table.holder("mesh/player.glb", 110), Some("nahid"));
    // Non-owner cannot release.
    assert!(table.release("mesh/player.glb", "teammate").is_err());
    // Owner re-acquiring refreshes.
    assert_eq!(table.acquire("mesh/player.glb", "nahid", 120, None), Ok(None));
    assert_eq!(table.lock_for("mesh/player.glb").unwrap().acquired_at, 120);
    // Owner releases; then anyone can take it.
    table.release("mesh/player.glb", "nahid").unwrap();
    assert!(table.is_empty());
    assert!(table.release("mesh/player.glb", "nahid").is_err());
    assert_eq!(table.acquire("mesh/player.glb", "teammate", 130, None), Ok(None));
}

#[test]
fn lock_ttl_expiry_and_takeover() {
    let mut table = AssetLockTable::new();
    table.acquire("tex/ground.png", "nahid", 0, Some(60)).unwrap();
    // Still held at t=59, expired at t=60.
    assert_eq!(table.holder("tex/ground.png", 59), Some("nahid"));
    assert_eq!(table.holder("tex/ground.png", 60), None);
    assert!(table.acquire("tex/ground.png", "teammate", 59, None).is_err());
    // Takeover after expiry reports the previous holder.
    assert_eq!(
        table.acquire("tex/ground.png", "teammate", 61, None),
        Ok(Some("nahid".to_string()))
    );
    // Prune drops expired only.
    table.acquire("tex/sky.png", "nahid", 61, Some(10)).unwrap();
    assert_eq!(table.prune_expired(100), 1);
    assert_eq!(table.len(), 1);
    // Force release is the admin override.
    assert_eq!(
        table.force_release("tex/ground.png"),
        Some("teammate".to_string())
    );
    assert_eq!(table.force_release("tex/ground.png"), None);
}

#[test]
fn locks_of_owner_sorted() {
    let mut table = AssetLockTable::new();
    table.acquire("b.png", "nahid", 0, None).unwrap();
    table.acquire("a.png", "nahid", 0, None).unwrap();
    table.acquire("c.png", "teammate", 0, None).unwrap();
    let mine: Vec<&str> = table
        .locks_of("nahid")
        .iter()
        .map(|l| l.asset.as_str())
        .collect();
    assert_eq!(mine, vec!["a.png", "b.png"]);
}

// ---- summary ----

#[test]
fn diff_summary_format() {
    let before = parse_scene("node Root\n  node Player health=100\n  node Old\n").unwrap();
    let after = parse_scene("node Root\n  node Player health=80 mana=50\n  node Enemy\n").unwrap();
    let summary = diff_summary(&diff_scenes(&before, &after));
    assert!(summary.contains("A  /Root/Enemy\n"), "{summary}");
    assert!(summary.contains("D  /Root/Old\n"), "{summary}");
    assert!(
        summary.contains("M  /Root/Player health: 100 -> 80\n"),
        "{summary}"
    );
    assert!(
        summary.contains("M  /Root/Player mana: (none) -> 50\n"),
        "{summary}"
    );
    assert!(
        summary.contains("1 added, 1 removed, 1 changed (2 properties)\n"),
        "{summary}"
    );
    assert_eq!(diff_summary(&diff_scenes(&before, &before)), "no changes\n");
}

#[test]
fn lock_summary_format() {
    let mut table = AssetLockTable::new();
    assert_eq!(lock_summary(&table, 0), "no locks\n");
    table.acquire("mesh/player.glb", "nahid", 0, Some(120)).unwrap();
    table.acquire("tex/old.png", "teammate", 0, Some(10)).unwrap();
    let summary = lock_summary(&table, 30);
    assert!(
        summary.contains("L  mesh/player.glb (nahid; expires in 90s)\n"),
        "{summary}"
    );
    assert!(
        summary.contains("L  tex/old.png (teammate; expired)\n"),
        "{summary}"
    );
    assert!(summary.contains("2 locks (1 active)\n"), "{summary}");
}
