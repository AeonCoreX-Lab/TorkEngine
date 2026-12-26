use tork_data::{parse, Registry, Value};

const SRC: &str = r#"
// zoo content
animal {
  name:t="lion"
  speed:r=12.5
  legs:i=4
  nocturnal:b=false
  home:p3=1, 2, 3
  tint:c=255, 180, 0
  diet {
    meat:r=8.0
  }
}
cub : animal {
  speed:r=6.0
  diet {
    meat:r=2.0
    milk:b=true
  }
}
"#;

#[test]
fn parse_typed_values_and_nesting() {
    let blocks = parse(SRC).unwrap();
    assert_eq!(blocks.len(), 2);
    let animal = &blocks[0];
    assert_eq!(animal.get_text("name", "?"), "lion");
    assert_eq!(animal.get_real("speed", 0.0), 12.5);
    assert_eq!(animal.get_int("legs", 0), 4);
    assert!(!animal.get_bool("nocturnal", true));
    assert_eq!(animal.get("home"), Some(&Value::Point3([1.0, 2.0, 3.0])));
    assert_eq!(animal.get("tint"), Some(&Value::Color([255, 180, 0, 255])));
    assert_eq!(animal.child("diet").unwrap().get_real("meat", 0.0), 8.0);
}

#[test]
fn inheritance_merges_and_overrides() {
    let mut reg = Registry::new();
    let changed = reg.load(parse(SRC).unwrap());
    assert_eq!(changed, vec!["animal".to_string(), "cub".to_string()]);
    let cub = reg.get("cub").unwrap();
    assert_eq!(cub.get_text("name", "?"), "lion"); // inherited
    assert_eq!(cub.get_real("speed", 0.0), 6.0); // overridden
    let diet = cub.child("diet").unwrap();
    assert_eq!(diet.get_real("meat", 0.0), 2.0);
    assert!(diet.get_bool("milk", false));
}

#[test]
fn hot_reload_reports_only_changed() {
    let mut reg = Registry::new();
    reg.load(parse(SRC).unwrap());
    let same = reg.load(parse(SRC).unwrap());
    assert!(same.is_empty());
    let edited = SRC.replace("speed:r=12.5", "speed:r=13.0");
    let changed = reg.load(parse(&edited).unwrap());
    // animal changed; cub inherits name but overrides speed, yet its
    // resolved form is unchanged because it overrides speed itself.
    assert_eq!(changed, vec!["animal".to_string()]);
}

#[test]
fn parse_errors_have_lines() {
    let err = parse("a {\n  x:q=1\n}").unwrap_err();
    assert_eq!(err.line, 2);
    assert!(parse("a { x:i= }").is_err());
    assert!(parse("a {").is_err());
}

#[test]
fn inheritance_cycle_does_not_hang() {
    let mut reg = Registry::new();
    reg.load(parse("a : b { x:i=1 }\nb : a { y:i=2 }").unwrap());
    assert!(reg.get("a").is_none());
}
