use tork_lua::{
    BindingRegistry, HostBinding, SandboxLimits, ScriptHost, ScriptManifest, ScriptValue,
};

fn main() {
    let mut reg = BindingRegistry::new();
    reg.declare(HostBinding::exact("log", 1).unwrap()).unwrap();
    let mut host = ScriptHost::new(reg, SandboxLimits::default()).unwrap();
    host.register_host_function("log", |args| {
        println!("[lua] {:?}", args[0]);
        Ok(ScriptValue::Nil)
    })
    .unwrap();

    if !ScriptHost::lua_enabled() {
        println!("built without the `lua` feature: host layer only, no interpreter linked");
        return;
    }
    let manifest = ScriptManifest::parse(
        "name = demo\nversion = 0.1.0\nentry = main.lua\nimports = log\n",
    )
    .unwrap();
    host.load_manifest_entry(
        &manifest,
        "function greet(name) log('hello ' .. name) return #name end",
    )
    .unwrap();
    let n = host
        .call("greet", &[ScriptValue::String("TorkEngine".into())])
        .unwrap();
    println!("greet returned {n:?}; os global present: {}", host.has_global("os"));
}
