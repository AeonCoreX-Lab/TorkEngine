use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use tork_modding::{
    assemble, load_mod, Error, HostRegistry, Limits, Manifest, Permission, Vm,
};

fn run(source: &str) -> tork_modding::Result<tork_modding::Outcome> {
    let program = assemble(source)?;
    let host = HostRegistry::new();
    Vm::new(Limits::default(), BTreeSet::new())?.run(&program, &host)
}

fn run_limits(source: &str, limits: Limits) -> tork_modding::Result<tork_modding::Outcome> {
    let program = assemble(source)?;
    let host = HostRegistry::new();
    Vm::new(limits, BTreeSet::new())?.run(&program, &host)
}

#[test]
fn arithmetic_program() {
    // (6 + 7) * 3 - 4 = 35
    let out = run("const 6\nconst 7\nadd\nconst 3\nmul\nconst 4\nsub\nhalt").unwrap();
    assert_eq!(out.value, 35);
    // Comparisons and logic push 0/1.
    assert_eq!(run("const 3\nconst 4\nlt\nhalt").unwrap().value, 1);
    assert_eq!(run("const 0\nnot\nhalt").unwrap().value, 1);
}

#[test]
fn loop_program_sums_1_to_10() {
    // locals: 0 = i, 1 = sum
    let src = "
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
        halt
    ";
    assert_eq!(run(src).unwrap().value, 55);
}

#[test]
fn recursive_function_call_fib() {
    let src = "
        const 10
        call fib 1
        halt
    fib:
        load 0
        const 2
        lt
        jz rec
        load 0
        ret
    rec:
        load 0
        const 1
        sub
        call fib 1
        load 0
        const 2
        sub
        call fib 1
        add
        ret
    ";
    assert_eq!(run(src).unwrap().value, 55);
}

#[test]
fn deterministic_same_outcome_and_fuel() {
    let src = "const 7\nconst 6\nmul\nconst 1\nadd\nhalt";
    let a = run(src).unwrap();
    let b = run(src).unwrap();
    assert_eq!(a, b);
    assert_eq!(a.value, 43);
}

#[test]
fn fuel_exhaustion_stops_infinite_loop() {
    let limits = Limits {
        fuel: 100,
        ..Limits::default()
    };
    let err = run_limits("loop:\n jmp loop", limits).unwrap_err();
    assert_eq!(err, Error::FuelExhausted { pc: 0, limit: 100 });
}

#[test]
fn host_call_whitelisted() {
    let logged = Rc::new(RefCell::new(Vec::new()));
    let sink = logged.clone();
    let mut host = HostRegistry::new();
    host.register("log_value", 1, Some(Permission::Log), move |args| {
        sink.borrow_mut().push(args[0]);
        Ok(0)
    })
    .unwrap();
    host.register("add_bonus", 1, None, |args| Ok(args[0] + 100))
        .unwrap();

    let program = assemble("const 41\nhost add_bonus 1\ndup\nhost log_value 1\ndrop\nhalt").unwrap();
    let granted = BTreeSet::from([Permission::Log]);
    let out = Vm::new(Limits::default(), granted)
        .unwrap()
        .run(&program, &host)
        .unwrap();
    assert_eq!(out.value, 141);
    assert_eq!(out.host_calls, 2);
    assert_eq!(*logged.borrow(), vec![141]);
}

#[test]
fn sandbox_escape_unregistered_host_rejected_before_run() {
    let host = HostRegistry::new(); // nothing whitelisted
    let program = assemble("host read_file 1\nhalt").unwrap();
    let vm = Vm::new(Limits::default(), BTreeSet::new()).unwrap();
    assert_eq!(
        vm.validate(&program, &host).unwrap_err(),
        Error::HostNotWhitelisted("read_file".into())
    );
    assert!(matches!(
        vm.run(&program, &host).unwrap_err(),
        Error::HostNotWhitelisted(_)
    ));
}

#[test]
fn sandbox_escape_forbidden_mnemonics_rejected() {
    for src in ["syscall 1", "open_file 0", "net_connect 0", "exec 0", "getenv 0"] {
        let err = assemble(src).unwrap_err();
        assert!(
            matches!(err, Error::Assemble { .. }),
            "{src} should be an assemble error, got {err:?}"
        );
    }
    assert!(matches!(
        assemble("frobnicate").unwrap_err(),
        Error::Assemble { .. }
    ));
}

#[test]
fn sandbox_escape_forbidden_manifest_permissions_rejected() {
    for perm in ["filesystem", "network", "process", "env"] {
        let text = format!("name = evil\nversion = 1.0.0\npermissions = {perm}\n");
        assert_eq!(
            Manifest::parse(&text).unwrap_err(),
            Error::ForbiddenPermission(perm.into())
        );
    }
    let text = "name = evil\nversion = 1.0.0\npermissions = teleport\n";
    assert_eq!(
        Manifest::parse(text).unwrap_err(),
        Error::UnknownPermission("teleport".into())
    );
}

#[test]
fn manifest_parse_and_permission_check() {
    let manifest = Manifest::parse(
        "# comment\nname = my_mod\nversion = 1.2.3\npermissions = log, spawn_entity\nentry = start\n",
    )
    .unwrap();
    assert_eq!(manifest.name, "my_mod");
    assert_eq!(manifest.version.to_string(), "1.2.3");
    assert!(manifest.has_permission(Permission::Log));
    assert_eq!(manifest.entry, "start");

    // Host policy allows only log: the mod is refused as a whole.
    let allowed = BTreeSet::from([Permission::Log]);
    assert!(matches!(
        manifest.check_allowed(&allowed).unwrap_err(),
        Error::PermissionDenied { .. }
    ));
    let allowed = BTreeSet::from([Permission::Log, Permission::SpawnEntity]);
    manifest.check_allowed(&allowed).unwrap();
}

#[test]
fn manifest_rejects_bad_input() {
    for text in [
        "version = 1.0.0\n",                                  // missing name
        "name = Bad Name\nversion = 1.0.0\n",                 // bad name
        "name = ok\nversion = 1.0\n",                         // bad version
        "name = ok\nversion = 1.0.0\nsurprise = yes\n",       // unknown key
        "name = ok\nname = again\nversion = 1.0.0\n",         // duplicate key
    ] {
        assert!(Manifest::parse(text).is_err(), "should reject: {text:?}");
    }
}

#[test]
fn host_permission_gate_enforced_at_load() {
    let mut host = HostRegistry::new();
    host.register("spawn", 1, Some(Permission::SpawnEntity), |_| Ok(1))
        .unwrap();
    // Mod declares only log, but calls a spawn_entity host function.
    let manifest = "name = sneaky\nversion = 0.1.0\npermissions = log\n";
    let src = "main:\n const 1\n host spawn 1\n halt\n";
    let allowed = BTreeSet::from([Permission::Log, Permission::SpawnEntity]);
    let err = load_mod(manifest, src, &host, &allowed, Limits::default())
        .err()
        .expect("load must fail");
    assert!(matches!(err, Error::PermissionDenied { .. }), "got {err:?}");
}

#[test]
fn load_mod_end_to_end() {
    let mut host = HostRegistry::new();
    host.register("log_value", 1, Some(Permission::Log), |_| Ok(0))
        .unwrap();
    let manifest = "name = greeter\nversion = 2.0.1\npermissions = log\n";
    let src = "main:\n const 20\n const 22\n add\n dup\n host log_value 1\n drop\n halt\n";
    let allowed = BTreeSet::from([Permission::Log]);
    let loaded = load_mod(manifest, src, &host, &allowed, Limits::default()).unwrap();
    let out = loaded.run(&host, Limits::default()).unwrap();
    assert_eq!(out.value, 42);
    assert_eq!(out.host_calls, 1);
}

#[test]
fn memory_limit_and_bounds() {
    // alloc + store/load round-trip: base address returned by alloc.
    let src = "
        const 4
        alloc
        dup
        const 99
        memstore
        memload
        halt
    ";
    assert_eq!(run(src).unwrap().value, 99);

    let limits = Limits {
        initial_memory_cells: 0,
        max_memory_cells: 16,
        ..Limits::default()
    };
    let err = run_limits("const 1000\nalloc\nhalt", limits).unwrap_err();
    assert_eq!(
        err,
        Error::MemoryLimit {
            requested_cells: 1000,
            limit: 16
        }
    );
    // Out-of-bounds access is an error, never a host memory read.
    let err = run_limits("const 9999\nmemload\nhalt", limits).unwrap_err();
    assert!(matches!(err, Error::MemoryOutOfBounds { .. }));
    let err = run("const -1\nmemload\nhalt").unwrap_err();
    assert!(matches!(err, Error::MemoryOutOfBounds { .. }));
}

#[test]
fn call_depth_limit_stops_unbounded_recursion() {
    let limits = Limits {
        fuel: 1_000_000,
        max_call_depth: 8,
        ..Limits::default()
    };
    let err = run_limits("main:\n call main 0\n halt", limits).unwrap_err();
    assert_eq!(err, Error::CallDepthLimit { limit: 8 });
}

#[test]
fn stack_limit_and_underflow() {
    let limits = Limits {
        fuel: 1_000_000,
        max_stack: 16,
        ..Limits::default()
    };
    let err = run_limits("const 1\nloop:\n dup\n jmp loop", limits).unwrap_err();
    assert_eq!(err, Error::StackOverflow { limit: 16 });
    assert!(matches!(
        run("add\nhalt").unwrap_err(),
        Error::StackUnderflow { .. }
    ));
}

#[test]
fn arithmetic_errors_are_clean() {
    assert_eq!(run("const 1\nconst 0\ndiv\nhalt").unwrap_err(), Error::DivisionByZero);
    assert_eq!(
        run("const 9223372036854775807\nconst 1\nadd\nhalt").unwrap_err(),
        Error::ArithmeticOverflow
    );
}

#[test]
fn panicking_host_function_is_contained() {
    let mut host = HostRegistry::new();
    host.register("boom", 0, None, |_| panic!("host bug")).unwrap();
    let program = assemble("host boom 0\nhalt").unwrap();
    let err = Vm::new(Limits::default(), BTreeSet::new())
        .unwrap()
        .run(&program, &host)
        .unwrap_err();
    assert!(matches!(err, Error::HostError { .. }), "got {err:?}");
}

#[test]
fn assembler_errors() {
    assert!(assemble("jmp nowhere").is_err()); // unknown label
    assert!(assemble("a:\n nop\na:\n nop").is_err()); // duplicate label
    assert!(assemble("const not_a_number").is_err());
    assert!(assemble("").is_err()); // empty program
    assert!(assemble("add 3").is_err()); // unexpected operand
}
