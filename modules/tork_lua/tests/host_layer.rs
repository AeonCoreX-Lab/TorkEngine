use tork_lua::{
    BindingRegistry, Error, HostBinding, SandboxLimits, ScriptHost, ScriptManifest, ScriptValue,
};

fn registry() -> BindingRegistry {
    let mut reg = BindingRegistry::new();
    reg.declare(HostBinding::exact("log", 1).unwrap()).unwrap();
    reg.declare(HostBinding::new("spawn_entity", 1, Some(3)).unwrap())
        .unwrap();
    reg
}

#[test]
fn manifest_imports_checked_against_whitelist() {
    let m = ScriptManifest::parse(
        "name = ai\nversion = 1.0.0\nentry = main.lua\nimports = log\n",
    )
    .unwrap();
    let mut host = ScriptHost::new(registry(), SandboxLimits::default()).unwrap();
    // Declared but not registered yet.
    assert!(matches!(
        host.load_manifest_entry(&m, "function tick() end"),
        Err(Error::Binding(_))
    ));
    host.register_host_function("log", |_| Ok(ScriptValue::Nil))
        .unwrap();
    // Undeclared function can never be registered.
    assert!(host
        .register_host_function("exec_shell", |_| Ok(ScriptValue::Nil))
        .is_err());
    // Duplicate registration rejected.
    assert!(host
        .register_host_function("log", |_| Ok(ScriptValue::Nil))
        .is_err());

    let bad = ScriptManifest::parse(
        "name = ai\nversion = 1.0.0\nentry = main.lua\nimports = exec_shell\n",
    )
    .unwrap();
    assert!(matches!(
        host.load_manifest_entry(&bad, ""),
        Err(Error::Binding(_))
    ));
}

#[cfg(not(feature = "lua"))]
#[test]
fn feature_off_execution_is_explicitly_disabled() {
    assert!(!ScriptHost::lua_enabled());
    let mut host = ScriptHost::new(registry(), SandboxLimits::default()).unwrap();
    assert_eq!(
        host.load_script("main.lua", "function tick() return 1 end"),
        Err(Error::FeatureDisabled)
    );
    assert_eq!(host.call("tick", &[]), Err(Error::FeatureDisabled));
    assert_eq!(host.eval("x", "return 1"), Err(Error::FeatureDisabled));
    assert!(!host.has_global("os"));
}
