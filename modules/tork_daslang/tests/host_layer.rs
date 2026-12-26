use tork_daslang::diagnostic::map_raw;
use tork_daslang::*;

#[test]
fn full_host_flow_without_sdk_is_explicit() {
    let mut registry = BindingRegistry::new();
    registry
        .register_type("Transform", vec![("position".into(), ScriptType::Vec3)])
        .unwrap();
    registry.register_function("fn log(string)".parse().unwrap()).unwrap();
    registry
        .register_function("fn set_transform(entity, Transform)".parse().unwrap())
        .unwrap();

    let mut host = ScriptHost::new(
        registry,
        SandboxLimits::default(),
        ModeConstraints { hot_reload_wanted: true, release_build: true, ..Default::default() },
    )
    .unwrap();
    let manifest = ScriptManifest::parse(
        "name = gameplay\nversion = 2.0.0\nmode = hybrid\nimports = fn log(string)\n",
    )
    .unwrap();
    assert_eq!(host.add_module(manifest).unwrap(), ExecutionMode::Hybrid);

    let results = host.process_queue();
    assert_eq!(results.len(), 1);
    // No SDK linked yet: explicit typed failure, never fake success.
    match &results[0].1 {
        Err(Error::FeatureDisabled) | Err(Error::NotImplemented(_)) => {}
        other => panic!("expected explicit typed error, got {other:?}"),
    }
    assert!(matches!(host.state("gameplay"), Some(ModuleState::Failed(_))));
}

#[test]
fn diagnostics_and_budget() {
    let d = map_raw("main.das:7:3: error: type mismatch in assignment");
    assert_eq!(d.code(), "TDAS002");
    let mut budget = Budget::new(SandboxLimits::default()).unwrap();
    budget.consume_fuel(1_000).unwrap();
    assert_eq!(budget.fuel_used(), 1_000);
}
