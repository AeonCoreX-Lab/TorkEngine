use tork_hub::cache::Cache;
use tork_hub::lockfile::Lockfile;
use tork_hub::manifest::Manifest;
use tork_hub::resolver::{Index, ResolveError, Resolver};
use tork_hub::sha256::{digest_matches, sha256_hex};
use tork_hub::version::{Version, VersionReq};
use tork_hub::{plan_install, InstallAction};

fn manifest(name: &str, version: &str, extra: &str, deps: &str) -> Manifest {
    let digest = sha256_hex(format!("{name}-{version}").as_bytes());
    let text = format!(
        r#"
[module]
name = "{name}"
version = "{version}"
description = "test module"
licence = "MIT"
{extra}

[compatibility]
engine = "0.1.x"
platforms = ["linux-x86_64", "android-arm64"]

[dependencies]
{deps}

[build]
distribution = "prebuilt"
artifact = "{name}-{version}.tar.gz"
sha256 = "{digest}"
size_bytes = 1000
"#
    );
    Manifest::parse(&text).expect("manifest parses")
}

#[test]
fn sha256_fips_vectors() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
    assert!(digest_matches(&sha256_hex(b"abc"), b"abc"));
    assert!(!digest_matches(&sha256_hex(b"abc"), b"abd"));
}

#[test]
fn version_requirements() {
    let v = Version::parse("1.2.3").unwrap();
    for (req, yes) in [
        ("*", true),
        ("=1.2.3", true),
        ("1.2.3", true),
        (">=1.0.0, <2.0.0", true),
        ("^1.0.0", true),
        ("^2.0.0", false),
        ("~1.2.0", true),
        ("~1.3.0", false),
        ("1.2.x", true),
        ("1.x", true),
        ("1.2", true),
        ("0.1.x", false),
        (">1.2.3", false),
    ] {
        assert_eq!(VersionReq::parse(req).unwrap().matches(&v), yes, "req {req}");
    }
    // 0.x caret pins the minor.
    let v01 = Version::parse("0.1.9").unwrap();
    assert!(VersionReq::parse("^0.1.0").unwrap().matches(&v01));
    assert!(!VersionReq::parse("^0.2.0").unwrap().matches(&v01));
}

#[test]
fn manifest_round_trip_and_guards() {
    let m = manifest("tork_vehicle", "0.1.0", "", "tork_physics = \">=0.1.0\"");
    let again = Manifest::parse(&m.to_toml()).unwrap();
    assert_eq!(m, again);

    // never_default + default_enabled is refused.
    let bad = manifest_text("never_default = true\ndefault_enabled = true");
    assert!(Manifest::parse(&bad).is_err());
    // Unknown keys are refused (typo safety).
    let bad = manifest_text("never_defualt = true");
    assert!(Manifest::parse(&bad).is_err());
    // Prebuilt without checksum is refused.
    let bad = manifest_text("").replace(
        &format!("sha256 = \"{}\"", sha256_hex(b"x")),
        "",
    );
    assert!(Manifest::parse(&bad).is_err());
    // Empty licence is refused.
    let bad = manifest_text("").replace("licence = \"MIT\"", "licence = \"\"");
    assert!(Manifest::parse(&bad).is_err());
}

fn manifest_text(extra: &str) -> String {
    format!(
        r#"
[module]
name = "tork_vehicle"
version = "0.1.0"
licence = "MIT"
{extra}
[compatibility]
engine = "0.1.x"
[build]
distribution = "prebuilt"
sha256 = "{}"
"#,
        sha256_hex(b"x")
    )
}

#[test]
fn resolver_picks_highest_and_orders_dependencies_first() {
    let mut index = Index::new();
    index.add(manifest("tork_physics", "0.1.0", "", ""));
    index.add(manifest("tork_physics", "0.1.2", "", ""));
    index.add(manifest("tork_vehicle", "0.1.0", "", "tork_physics = \"^0.1.0\""));
    let resolver = Resolver::new(&index, Version::parse("0.1.0").unwrap(), "linux-x86_64");
    let res = resolver.resolve(&[("tork_vehicle", "*")]).unwrap();
    let names: Vec<&str> = res.order.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, ["tork_physics", "tork_vehicle"]);
    assert_eq!(res.get("tork_physics").unwrap().version, Version::new(0, 1, 2));
    assert_eq!(res.download_bytes(), 2000);
}

#[test]
fn resolver_errors_are_honest() {
    let mut index = Index::new();
    index.add(manifest("tork_physics", "0.1.0", "", ""));
    index.add(manifest(
        "tork_restricted",
        "0.1.0",
        "never_default = true",
        "",
    ));
    index.add(manifest(
        "tork_wrapper",
        "0.1.0",
        "",
        "tork_restricted = \"*\"",
    ));
    let engine = Version::parse("0.1.0").unwrap();
    let resolver = Resolver::new(&index, engine, "linux-x86_64");

    assert!(matches!(
        resolver.resolve(&[("nope", "*")]),
        Err(ResolveError::UnknownModule(_))
    ));
    assert!(matches!(
        resolver.resolve(&[("tork_physics", ">=9.0.0")]),
        Err(ResolveError::NoMatchingVersion { .. })
    ));
    // Implicit never-default pull-in is refused...
    assert!(matches!(
        resolver.resolve(&[("tork_wrapper", "*")]),
        Err(ResolveError::NeverDefaultImplicit(_))
    ));
    // ...but explicit opt-in works.
    assert!(resolver
        .resolve(&[("tork_wrapper", "*"), ("tork_restricted", "*")])
        .is_ok());

    // Platform and engine gates.
    let win = Resolver::new(&index, engine, "windows-x86_64");
    assert!(matches!(
        win.resolve(&[("tork_physics", "*")]),
        Err(ResolveError::UnsupportedPlatform { .. })
    ));
    let future = Resolver::new(&index, Version::parse("9.0.0").unwrap(), "linux-x86_64");
    assert!(matches!(
        future.resolve(&[("tork_physics", "*")]),
        Err(ResolveError::IncompatibleEngine { .. })
    ));
}

#[test]
fn resolver_detects_cycles_and_conflicts() {
    let mut index = Index::new();
    index.add(manifest("mod_a", "0.1.0", "", "mod_b = \"*\""));
    index.add(manifest("mod_b", "0.1.0", "", "mod_a = \"*\""));
    index.add(manifest("mod_c", "0.1.0", "", ""));
    index.add(manifest("mod_c", "0.2.0", "", ""));
    index.add(manifest("mod_d", "0.1.0", "", "mod_c = \"<0.2.0\""));
    let resolver = Resolver::new(&index, Version::parse("0.1.0").unwrap(), "linux-x86_64");
    assert!(matches!(
        resolver.resolve(&[("mod_a", "*")]),
        Err(ResolveError::Cycle(_))
    ));
    assert!(matches!(
        resolver.resolve(&[("mod_d", "*"), ("mod_c", ">=0.2.0")]),
        Err(ResolveError::Conflict { .. }) | Err(ResolveError::NoMatchingVersion { .. })
    ));
}

#[test]
fn lockfile_round_trip_and_plan() {
    let mut index = Index::new();
    index.add(manifest("tork_physics", "0.1.0", "", ""));
    index.add(manifest("tork_vehicle", "0.1.0", "", "tork_physics = \"*\""));
    let engine = Version::parse("0.1.0").unwrap();
    let res = Resolver::new(&index, engine, "linux-x86_64")
        .resolve(&[("tork_vehicle", "*")])
        .unwrap();
    let lock = Lockfile::from_resolution(engine, "linux-x86_64", &res);
    let parsed = Lockfile::parse(&lock.to_toml()).unwrap();
    assert_eq!(lock, parsed);

    let dir = std::env::temp_dir().join(format!("tork-hub-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let cache = Cache::open(&dir).unwrap();

    // Nothing cached: both packs are downloads.
    let plan = plan_install(&lock, &cache);
    assert_eq!(plan.downloads(), 2);
    assert!(!plan.is_offline_ready());

    // Cache the physics pack with its pinned checksum.
    let physics = lock.get("tork_physics").unwrap();
    let bytes = b"tork_physics-0.1.0".to_vec();
    cache
        .put(&bytes, physics.sha256.as_deref())
        .unwrap();
    let plan = plan_install(&lock, &cache);
    assert_eq!(plan.downloads(), 1);
    assert!(matches!(plan.actions[0], InstallAction::Cached { .. }));

    // Wrong bytes against a pin are refused and store nothing.
    let vehicle = lock.get("tork_vehicle").unwrap();
    assert!(cache.put(b"tampered", vehicle.sha256.as_deref()).is_err());
    assert!(!cache.contains(vehicle.sha256.as_deref().unwrap()));

    // Manifest cache rebuilds an offline index.
    for m in &res.order {
        cache.put_manifest(m).unwrap();
    }
    let (offline_index, skipped) = cache.index().unwrap();
    assert!(skipped.is_empty());
    assert_eq!(offline_index.len(), 2);

    // Tampering with a cached artifact is detected on read.
    let digest = physics.sha256.clone().unwrap();
    let path = dir
        .join("artifacts")
        .join(&digest[..2])
        .join(&digest);
    std::fs::write(&path, b"evil").unwrap();
    assert!(cache.get(&digest).is_err());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sample_index_manifests_parse_and_resolve() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../hub/modules");
    let mut index = Index::new();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) == Some("toml") {
            let text = std::fs::read_to_string(&path).unwrap();
            index.add(Manifest::parse(&text).unwrap_or_else(|e| panic!("{path:?}: {e}")));
        }
    }
    assert_eq!(index.len(), 3);
    let res = Resolver::new(&index, Version::parse("0.1.0").unwrap(), "android-arm64")
        .resolve(&[("tork_vehicle", "*"), ("tork_daslang", "*")])
        .unwrap();
    assert_eq!(res.order.len(), 3);
}
