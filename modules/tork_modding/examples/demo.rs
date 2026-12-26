use std::collections::BTreeSet;

use tork_modding::{load_mod, HostRegistry, Limits, Permission};

fn main() {
    let mut host = HostRegistry::new();
    host.register("log_value", 1, Some(Permission::Log), |args| {
        println!("[mod log] {}", args[0]);
        Ok(0)
    })
    .unwrap();

    let manifest = "\
name = demo_mod
version = 1.0.0
permissions = log
";
    // Sum 1..=10, log it, return it.
    let source = "\
main:
    const 1
    store 0
    const 0
    store 1
loop:
    load 0
    const 10
    gt
    jnz done
    load 1
    load 0
    add
    store 1
    load 0
    const 1
    add
    store 0
    jmp loop
done:
    load 1
    dup
    host log_value 1
    drop
    halt
";
    let allowed = BTreeSet::from([Permission::Log]);
    let loaded = load_mod(manifest, source, &host, &allowed, Limits::default())
        .expect("demo mod must load");
    let outcome = loaded.run(&host, Limits::default()).expect("demo mod must run");
    println!(
        "{} v{} -> value={}, fuel_used={}, host_calls={}",
        loaded.manifest.name,
        loaded.manifest.version,
        outcome.value,
        outcome.fuel_used,
        outcome.host_calls
    );
}
