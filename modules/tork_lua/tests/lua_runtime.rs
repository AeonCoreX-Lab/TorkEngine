#![cfg(feature = "lua")]

use std::sync::{Arc, Mutex};
use tork_lua::{
    BindingRegistry, Error, HostBinding, SandboxLimits, ScriptHost, ScriptManifest, ScriptValue,
};

fn host_with_log(limits: SandboxLimits) -> (ScriptHost, Arc<Mutex<Vec<String>>>) {
    let mut reg = BindingRegistry::new();
    reg.declare(HostBinding::exact("log", 1).unwrap()).unwrap();
    reg.declare(HostBinding::exact("add_bonus", 2).unwrap()).unwrap();
    let mut host = ScriptHost::new(reg, limits).unwrap();
    let logs = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&logs);
    host.register_host_function("log", move |args| {
        sink.lock().unwrap().push(format!("{:?}", args[0]));
        Ok(ScriptValue::Nil)
    })
    .unwrap();
    host.register_host_function("add_bonus", |args| {
        let a = args[0].as_integer().ok_or("arg 1 must be integer")?;
        let b = args[1].as_integer().ok_or("arg 2 must be integer")?;
        Ok(ScriptValue::Integer(a + b))
    })
    .unwrap();
    (host, logs)
}

#[test]
fn real_lua_runs_and_calls_whitelisted_host_functions() {
    assert!(ScriptHost::lua_enabled());
    let (mut host, logs) = host_with_log(SandboxLimits::default());
    let manifest = ScriptManifest::parse(
        "name = ai\nversion = 1.0.0\nentry = main.lua\nimports = log, add_bonus\n",
    )
    .unwrap();
    host.load_manifest_entry(
        &manifest,
        r#"
        function on_tick(dt, entity)
            log(entity.name)
            return { hp = add_bonus(entity.hp, 5), speed = dt * 2.0, tags = {"a", "b"} }
        end
        "#,
    )
    .unwrap();
    let entity = ScriptValue::Table(vec![
        ("hp".into(), ScriptValue::Integer(10)),
        ("name".into(), ScriptValue::String("tork".into())),
    ]);
    let out = host
        .call("on_tick", &[ScriptValue::Number(0.5), entity])
        .unwrap();
    assert_eq!(out.table_get("hp"), Some(&ScriptValue::Integer(15)));
    assert_eq!(out.table_get("speed"), Some(&ScriptValue::Number(1.0)));
    assert_eq!(
        out.table_get("tags"),
        Some(&ScriptValue::List(vec![
            ScriptValue::String("a".into()),
            ScriptValue::String("b".into())
        ]))
    );
    assert_eq!(logs.lock().unwrap().len(), 1);
    // Lua 5.4 integer/float distinction survives the boundary.
    assert_eq!(
        host.eval("t", "return 7 // 2").unwrap(),
        ScriptValue::Integer(3)
    );
    assert_eq!(
        host.eval("t", "return 7 / 2").unwrap(),
        ScriptValue::Number(3.5)
    );
}

#[test]
fn sandbox_has_no_dangerous_globals() {
    let (mut host, _) = host_with_log(SandboxLimits::default());
    for name in ["os", "io", "package", "debug", "require", "load", "dofile", "loadfile", "print"] {
        assert!(!host.has_global(name), "`{name}` must not be present");
        assert_eq!(
            host.eval("probe", &format!("return {name}")).unwrap(),
            ScriptValue::Nil,
            "`{name}` must evaluate to nil in scripts"
        );
    }
    // Safe libraries are present.
    assert!(host.has_global("math"));
    assert!(host.has_global("string"));
    assert!(host.has_global("table"));
    assert_eq!(
        host.eval("t", "return math.max(2, 9)").unwrap(),
        ScriptValue::Integer(9)
    );
}

#[test]
fn instruction_limit_aborts_infinite_loop() {
    let limits = SandboxLimits {
        max_instructions: 100_000,
        hook_interval: 1_000,
        ..SandboxLimits::default()
    };
    let (mut host, _) = host_with_log(limits);
    host.load_script("loop.lua", "function spin() while true do end end")
        .unwrap();
    assert!(matches!(
        host.call("spin", &[]),
        Err(Error::InstructionLimit { limit: 100_000 })
    ));
    // VM is still usable after the abort.
    assert_eq!(host.eval("t", "return 1 + 1").unwrap(), ScriptValue::Integer(2));
}

#[test]
fn memory_limit_aborts_huge_allocation() {
    let limits = SandboxLimits {
        memory_bytes: 1024 * 1024,
        max_instructions: 100_000_000,
        ..SandboxLimits::default()
    };
    let (mut host, _) = host_with_log(limits);
    let err = host
        .eval("bomb", "local t = {} for i = 1, 1000000 do t[i] = string.rep('x', 1024) end return #t")
        .unwrap_err();
    assert!(
        matches!(err, Error::MemoryLimit { .. } | Error::Runtime(_)),
        "expected memory/runtime abort, got {err:?}"
    );
}

#[test]
fn errors_are_typed() {
    let (mut host, _) = host_with_log(SandboxLimits::default());
    assert!(matches!(
        host.load_script("bad.lua", "function broken( "),
        Err(Error::Syntax(_))
    ));
    assert!(matches!(
        host.call("missing_fn", &[]),
        Err(Error::UnknownFunction(_))
    ));
    host.load_script("e.lua", "function boom() error('kaboom') end")
        .unwrap();
    match host.call("boom", &[]) {
        Err(Error::Runtime(m)) => assert!(m.contains("kaboom"), "{m}"),
        other => panic!("expected runtime error, got {other:?}"),
    }
    // Host-function arity is enforced inside Lua calls.
    assert!(matches!(
        host.eval("t", "return add_bonus(1)"),
        Err(Error::Runtime(_))
    ));
    // Functions cannot cross back into the host.
    assert!(matches!(
        host.eval("t", "return function() end"),
        Err(Error::Conversion(_))
    ));
    // Bytecode chunks are rejected.
    assert!(matches!(
        host.load_script("bc", "\u{1b}Lua fake"),
        Err(Error::Source(_))
    ));
}
