//! Real native VM smoke test. Only compiled with the
//! `quirrel-ffi` feature, which links the Quirrel VM built from
//! the pinned source (see README / native-quirrel workflow).
#![cfg(feature = "quirrel-ffi")]

use std::time::Duration;
use tork_quirrel::ffi::NativeVm;
use tork_quirrel::{SandboxLimits, ScriptManifest};

fn manifest_for(entry: &std::path::Path) -> ScriptManifest {
    // Manifest entry paths are relative .nut paths; the native
    // loader opens the path as given, so run from the temp dir.
    let _ = entry;
    ScriptManifest::parse(
        "name = smoke\nversion = 0.1.0\nentry = main.nut\nsources = main.nut\ncapabilities = generators\n",
    )
    .unwrap()
}

#[test]
fn native_vm_compiles_calls_and_resumes_generator() {
    let dir = std::env::temp_dir().join(format!("tork-quirrel-smoke-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("main.nut"),
        "function tork_smoke() { return 40 + 2 }\n\
         function tork_counter() { yield 1; yield 2; yield 3 }\n\
         class TorkThing { value = 7\n\
           function get() { return this.value } }\n\
         function tork_class_value() { let t = TorkThing(); return t.get() }\n\
         return { tork_smoke = tork_smoke, tork_counter = tork_counter,\n\
                  tork_class_value = tork_class_value }\n",
    )
    .unwrap();
    let prev = std::env::current_dir().unwrap();
    std::env::set_current_dir(&dir).unwrap();

    let manifest = manifest_for(&dir.join("main.nut"));
    let limits = SandboxLimits {
        max_time: Duration::from_secs(5),
        ..SandboxLimits::default()
    };
    let mut vm = NativeVm::new(&manifest, limits).unwrap();
    vm.load_module(&manifest).unwrap();
    assert_eq!(vm.call_int("tork_smoke").unwrap(), 42);
    assert_eq!(vm.call_int("tork_class_value").unwrap(), 7);

    let gen = vm.start_generator("tork_counter").unwrap();
    let mut yielded = Vec::new();
    while let Some(v) = vm.resume_generator(gen).unwrap() {
        yielded.push(v);
        assert!(yielded.len() <= 3, "generator did not finish: {yielded:?}");
    }
    assert_eq!(yielded, vec![1, 2, 3]);

    let _ = vm.collect_garbage();
    drop(vm);
    std::env::set_current_dir(prev).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    println!("QUIRREL_NATIVE_OK call=42 class=7 generator=1,2,3");
}
