use tork_modules::{ModuleSet, ToggleTier, MODULES};

#[test]
fn defaults_runtime_on_compile_time_off() {
    let set = ModuleSet::defaults();
    for m in MODULES {
        match m.tier {
            // Compile-time backends are off by default, except
            // user-decided defaults (daslang, 2026-12-26).
            ToggleTier::CompileTime => {
                assert_eq!(set.is_enabled(m.name), m.default_enabled, "{}", m.name)
            }
            ToggleTier::Runtime => {
                assert_eq!(set.is_enabled(m.name), m.default_enabled, "{}", m.name)
            }
        }
    }
    // Standing rule: never defaults.
    assert!(!set.is_enabled("NVIDIA FleX / PBF"));
    assert!(!set.is_enabled("Intel XeSS"));
}

#[test]
fn runtime_tick_without_rebuild() {
    let mut set = ModuleSet::defaults();
    assert!(set.is_enabled("WaveFunctionCollapse"));
    set.set_runtime("WaveFunctionCollapse", false).unwrap();
    assert!(!set.is_enabled("WaveFunctionCollapse"));
    set.set_runtime("wavefunctioncollapse", true).unwrap();
    assert!(set.is_enabled("WaveFunctionCollapse"));
}

#[test]
fn compile_time_tick_needs_rebuild() {
    let mut set = ModuleSet::defaults();
    let err = set.set_runtime("Steam Audio", true).unwrap_err();
    assert!(err.to_string().contains("rebuild"));
    set.set_compile_time("Steam Audio", true).unwrap();
    assert!(set.is_enabled("Steam Audio"));
    let flags = set.compile_flags();
    assert!(flags.contains(&"steam-audio".to_string()), "{flags:?}");
    // daslang is default-enabled (user decision 2026-12-26).
    assert!(flags.contains(&"daslang-scripting".to_string()), "{flags:?}");
}

#[test]
fn export_ships_only_enabled() {
    let mut set = ModuleSet::defaults();
    set.set_runtime("Ink (Inkle)", false).unwrap();
    set.set_compile_time("Terrain3D", true).unwrap();
    let manifest = set.export_manifest();
    assert!(!manifest.contains("Ink (Inkle)"));
    assert!(manifest.contains("Terrain3D\tcompile-time"));
    assert!(manifest.contains("zstd\truntime"));
    assert_eq!(manifest.lines().count(), set.enabled_modules().len());
}

#[test]
fn config_roundtrip() {
    let mut set = ModuleSet::defaults();
    set.set_runtime("LZ4", false).unwrap();
    set.set_compile_time("FidelityFX FSR 3.1", true).unwrap();
    let text = set.to_config();
    let back = ModuleSet::from_config(&text).unwrap();
    assert!(!back.is_enabled("LZ4"));
    assert!(back.is_enabled("FidelityFX FSR 3.1"));
    assert_eq!(back.export_manifest(), set.export_manifest());
    assert!(ModuleSet::from_config("Nope = on").is_err());
    assert!(ModuleSet::from_config("LZ4 = maybe").is_err());
}
