use tork_quirrel::diagnostic::map_raw;
use tork_quirrel::*;

#[test]
fn full_host_flow_without_vm_is_explicit() {
    let mut registry = BindingRegistry::new();
    registry
        .register_class(HostClass {
            name: "Transform".into(),
            base: None,
            fields: vec![("position".into(), ValueType::Table)],
            methods: vec!["function move_to(table) -> null".parse().unwrap()],
            constructor: Some(vec![ValueType::Table]),
        })
        .unwrap();
    registry.register_function("function log(string)".parse().unwrap()).unwrap();
    registry
        .register_generator("generator function patrol(Transform) -> table".parse().unwrap())
        .unwrap();

    let mut host = ScriptHost::new(registry, SandboxLimits::default()).unwrap();
    let manifest = ScriptManifest::parse(
        "name = gameplay\nversion = 2.0.0\n\
         capabilities = classes, generators, hot_reload, static_analysis\n\
         classes = Transform\n\
         imports = function log(string), generator function patrol(Transform) -> table\n",
    )
    .unwrap();
    host.add_module(manifest).unwrap();
    assert_eq!(host.queued(), 1);

    let results = host.process_queue();
    assert_eq!(results.len(), 1);
    // Feature off: FeatureDisabled. Feature on: the entry file
    // does not exist, a real native load failure. Never fake success.
    match &results[0].1 {
        Err(Error::FeatureDisabled) | Err(Error::Native(_)) => {}
        other => panic!("expected explicit typed error, got {other:?}"),
    }
    assert!(matches!(host.state("gameplay"), Some(ModuleState::Failed(_))));
}

#[test]
fn diagnostics_and_gc_budget() {
    let d = map_raw("main.nut line = (7) column = (3) : error syntax error near '}'");
    assert_eq!(d.code(), "TQR001");
    let g = map_raw("main.nut:20:9: error: cannot resume a dead generator");
    assert_eq!(g.code(), "TQR006");

    let mut budget = Budget::new(SandboxLimits::default(), 2).unwrap();
    assert_eq!(budget.alloc_object(64).unwrap(), GcAdvice::None);
    assert_eq!(budget.alloc_object(64).unwrap(), GcAdvice::CollectCycles);
    assert_eq!(budget.collect_cycles(1, 64), 1);
    budget.open_generator(32).unwrap();
    assert_eq!(budget.stack_slots_used(), 32);
    budget.close_generator(32);
    assert_eq!(budget.stack_slots_used(), 0);
}
