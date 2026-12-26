//! Real native SDK smoke test. Only compiled with the
//! `daslang-ffi` feature, which links the daslang SDK built
//! from the pinned source (see README / native-daslang
//! workflow).
#![cfg(feature = "daslang-ffi")]

use std::ffi::c_void;
use std::time::Duration;
use tork_daslang::ffi::NativeHost;
use tork_daslang::{ExecutionMode, SandboxLimits, ScriptManifest};

extern "C" fn host_answer(_user: *mut c_void) -> i32 {
    42
}

#[test]
fn native_sdk_compiles_calls_and_binds_host_function() {
    let dir = std::env::temp_dir().join(format!("tork-daslang-smoke-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let entry = dir.join("main.das");
    std::fs::write(
        &entry,
        "options gen2\n\
         require tork_host\n\
         [export]\n\
         def tork_smoke() : int {\n\
             return tork_host_answer()\n\
         }\n\
         [export]\n\
         def tork_math() : int {\n\
             var total = 0\n\
             for (i in range(5)) {\n\
                 total += i\n\
             }\n\
             return total\n\
         }\n",
    )
    .unwrap();

    let manifest = ScriptManifest::parse(&format!(
        "name = smoke\nversion = 0.1.0\nentry = {}\nsources = main.das\n",
        entry.display()
    ))
    .unwrap_or_else(|_| {
        // Manifest entry paths are relative .das paths; fall back
        // to running from the temp dir with a relative entry.
        ScriptManifest::parse(
            "name = smoke\nversion = 0.1.0\nentry = main.das\nsources = main.das\n",
        )
        .unwrap()
    });
    let prev = std::env::current_dir().unwrap();
    if manifest.entry == "main.das" {
        std::env::set_current_dir(&dir).unwrap();
    }

    let limits = SandboxLimits {
        max_time: Duration::from_secs(10),
        ..SandboxLimits::default()
    };
    let mut host = NativeHost::new(limits).unwrap();
    host.register_host_function(
        "fn tork_host_answer() -> int",
        host_answer,
        std::ptr::null_mut(),
    )
    .unwrap();
    host.compile(&manifest, ExecutionMode::Interpreter).unwrap();
    assert_eq!(host.call_int("tork_smoke").unwrap(), 42);
    assert_eq!(host.call_int("tork_math").unwrap(), 10);

    // AOT is an explicit bridge error, never a silent downgrade.
    let err = host.compile(&manifest, ExecutionMode::Aot).unwrap_err();
    assert!(format!("{err}").contains("interpreter"), "{err}");

    drop(host);
    std::env::set_current_dir(prev).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    println!("DASLANG_NATIVE_OK host=42 math=10");
}
