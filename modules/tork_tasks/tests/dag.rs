use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tork_tasks::{DagError, FrameGraph, Pin, Pool, PoolConfig, Priority, ResourceId, Scheduler};

const TRANSFORMS: ResourceId = ResourceId::new(1);
const INSTANCE_BUFFER: ResourceId = ResourceId::new(2);
const AUDIO_BUS: ResourceId = ResourceId::new(3);

fn frame_graph(order: Arc<Mutex<Vec<&'static str>>>) -> FrameGraph {
    let mut g = FrameGraph::new();
    let rec = |g: &mut FrameGraph, name: &'static str, pool, prio, cost| {
        let o = order.clone();
        g.add(name, pool, prio, cost, move || o.lock().unwrap().push(name))
    };
    let sim = rec(&mut g, "ecs_sim", Pool::Ecs, Priority::Normal, 400);
    let anim = rec(&mut g, "ecs_anim", Pool::Ecs, Priority::Normal, 200);
    let mirror = rec(&mut g, "vram_mirror", Pool::Render, Priority::Normal, 100);
    let cull = rec(&mut g, "gpu_cull_prep", Pool::Render, Priority::High, 150);
    let audio = rec(&mut g, "audio_mix", Pool::Audio, Priority::Low, 80);
    g.writes(sim, &[TRANSFORMS]).unwrap();
    g.writes(anim, &[TRANSFORMS]).unwrap();
    g.reads(mirror, &[TRANSFORMS]).unwrap();
    g.writes(mirror, &[INSTANCE_BUFFER]).unwrap();
    g.reads(cull, &[INSTANCE_BUFFER]).unwrap();
    g.writes(audio, &[AUDIO_BUS]).unwrap();
    g
}

#[test]
fn plan_is_deterministic_and_pool_aware() {
    let order = Arc::new(Mutex::new(Vec::new()));
    let plan = frame_graph(order).validate().unwrap();
    // Resource conflicts serialise sim -> anim -> mirror -> cull;
    // audio (Critical pool base) is ready first.
    assert_eq!(
        plan.names(),
        vec![
            "audio_mix",
            "ecs_sim",
            "ecs_anim",
            "vram_mirror",
            "gpu_cull_prep"
        ]
    );
    let audio = &plan.order[0];
    assert_eq!(
        audio.effective_priority,
        Priority::Critical,
        "pool base lifts Low node"
    );
    assert_eq!(
        plan.critical_path,
        vec!["ecs_sim", "ecs_anim", "vram_mirror", "gpu_cull_prep"]
    );
    assert_eq!(plan.critical_path_us, 850);
    assert_eq!(plan.levels.len(), 4);
    assert_eq!(plan.max_width, 2);
    assert_eq!(plan.pools[&Pool::Ecs].nodes, 2);
    assert_eq!(plan.pools[&Pool::Render].cost_us, 250);
    // Deterministic: rebuilding yields the identical plan.
    let order2 = Arc::new(Mutex::new(Vec::new()));
    assert_eq!(frame_graph(order2).validate().unwrap(), plan);
}

#[test]
fn plan_does_not_depend_on_insertion_order() {
    // Same graph, nodes declared in reverse order, explicit edges
    // instead of resource derivation (derived edges follow
    // declaration order by design).
    let build = |names: &[&'static str]| {
        let mut g = FrameGraph::new();
        let mut ids = std::collections::HashMap::new();
        for &name in names {
            let (pool, cost) = match name {
                "a" => (Pool::Ecs, 10),
                "b" => (Pool::Ecs, 10),
                "c" => (Pool::Render, 10),
                _ => (Pool::Audio, 10),
            };
            ids.insert(name, g.add(name, pool, Priority::Normal, cost, || {}));
        }
        g.depends_on(ids["c"], ids["a"]).unwrap();
        g.depends_on(ids["c"], ids["b"]).unwrap();
        g.validate().unwrap()
    };
    let forward = build(&["a", "b", "c", "d"]);
    let reverse = build(&["d", "c", "b", "a"]);
    assert_eq!(forward, reverse);
    assert_eq!(forward.names()[0], "d", "audio pool priority first");
}

#[test]
fn cycle_is_reported_by_name_and_nothing_runs() {
    let ran = Arc::new(AtomicUsize::new(0));
    let mut g = FrameGraph::new();
    let r = ran.clone();
    let a = g.add("alpha", Pool::Ecs, Priority::Normal, 1, move || {
        r.fetch_add(1, Ordering::Relaxed);
    });
    let b = g.add("beta", Pool::Render, Priority::Normal, 1, || {});
    let c = g.add("gamma", Pool::Audio, Priority::Normal, 1, || {});
    g.depends_on(b, a).unwrap();
    g.depends_on(c, b).unwrap();
    g.depends_on(a, c).unwrap();
    assert_eq!(
        g.validate().unwrap_err(),
        DagError::Cycle(vec![
            "alpha".into(),
            "beta".into(),
            "gamma".into(),
            "alpha".into()
        ])
    );
    let sched = Scheduler::new(2);
    assert!(matches!(g.submit(&sched), Err(DagError::Cycle(_))));
    std::thread::sleep(std::time::Duration::from_millis(30));
    assert_eq!(ran.load(Ordering::Relaxed), 0, "cyclic graph ran work");
    sched.shutdown();
}

#[test]
fn validation_rejects_bad_declarations() {
    let mut g = FrameGraph::new();
    let a = g.add("dup", Pool::Ecs, Priority::Normal, 1, || {});
    g.add("dup", Pool::Ecs, Priority::Normal, 1, || {});
    assert_eq!(
        g.validate().unwrap_err(),
        DagError::DuplicateName("dup".into())
    );

    let mut g = FrameGraph::new();
    let a2 = g.add("solo", Pool::Custom(3), Priority::Normal, 1, || {});
    assert_eq!(g.validate().unwrap_err(), DagError::UnknownPool(3));
    g.set_pool(Pool::Custom(3), PoolConfig::new(Priority::High));
    assert_eq!(
        g.validate().unwrap().order[0].effective_priority,
        Priority::High
    );

    let mut g = FrameGraph::new();
    let x = g.add("x", Pool::Ecs, Priority::Normal, 1, || {});
    assert_eq!(
        g.depends_on(x, x),
        Err(DagError::SelfDependency("x".into()))
    );
    assert_eq!(
        g.depends_on(x, tork_tasks::DagNodeId(99)),
        Err(DagError::UnknownNode(tork_tasks::DagNodeId(99)))
    );
    let _ = a;
    let _ = a2;
}

#[test]
fn submit_executes_respecting_dependencies_and_pools() {
    let sched = Scheduler::new(4);
    for _ in 0..20 {
        let order = Arc::new(Mutex::new(Vec::new()));
        let (handle, plan) = frame_graph(order.clone()).submit(&sched).unwrap();
        handle.wait().unwrap();
        let order = order.lock().unwrap();
        assert_eq!(order.len(), 5);
        let pos = |n: &str| order.iter().position(|x| *x == n).unwrap();
        assert!(pos("ecs_sim") < pos("ecs_anim"));
        assert!(pos("ecs_anim") < pos("vram_mirror"));
        assert!(pos("vram_mirror") < pos("gpu_cull_prep"));
        assert_eq!(plan.node_count(), 5);
    }
    sched.shutdown();
}

#[test]
fn run_inline_is_exactly_plan_order() {
    let order = Arc::new(Mutex::new(Vec::new()));
    let report = frame_graph(order.clone()).run_inline().unwrap();
    assert!(report.panicked.is_empty());
    assert_eq!(*order.lock().unwrap(), report.plan.names());
    // Repeated inline runs are bit-identical in order.
    let order2 = Arc::new(Mutex::new(Vec::new()));
    let report2 = frame_graph(order2.clone()).run_inline().unwrap();
    assert_eq!(*order.lock().unwrap(), *order2.lock().unwrap());
    assert_eq!(report.plan, report2.plan);
}

#[test]
fn inline_panic_is_recorded_and_rest_still_runs() {
    let mut g = FrameGraph::new();
    let ran = Arc::new(AtomicUsize::new(0));
    let a = g.add("boom", Pool::Ecs, Priority::Normal, 1, || {
        panic!("node boom")
    });
    let r = ran.clone();
    let b = g.add("after", Pool::Ecs, Priority::Normal, 1, move || {
        r.fetch_add(1, Ordering::Relaxed);
    });
    g.depends_on(b, a).unwrap();
    let report = g.run_inline().unwrap();
    assert_eq!(report.panicked, vec!["boom".to_string()]);
    assert_eq!(ran.load(Ordering::Relaxed), 1);
}

#[test]
fn pool_pin_and_node_override_apply() {
    let sched = Scheduler::new(2);
    let main_id = std::thread::current().id();
    let ran_on = Arc::new(Mutex::new(Vec::new()));
    let mut g = FrameGraph::new();
    g.set_pool(Pool::Render, PoolConfig::pinned(Priority::High, Pin::Main));
    let r = ran_on.clone();
    g.add(
        "gpu_submit",
        Pool::Render,
        Priority::Normal,
        10,
        move || {
            r.lock().unwrap().push(std::thread::current().id());
        },
    );
    let plan = g.validate().unwrap();
    assert_eq!(plan.order[0].pin, Some(Pin::Main));
    let (handle, _) = g.submit(&sched).unwrap();
    // Main-pinned node runs via helping wait on the main thread.
    handle.wait().unwrap();
    assert_eq!(*ran_on.lock().unwrap(), vec![main_id]);
    sched.shutdown();
}

#[test]
fn read_read_does_not_serialise_but_write_does() {
    let mut g = FrameGraph::new();
    let a = g.add("read_a", Pool::Ecs, Priority::Normal, 5, || {});
    let b = g.add("read_b", Pool::Ecs, Priority::Normal, 5, || {});
    let c = g.add("write_c", Pool::Ecs, Priority::Normal, 5, || {});
    g.reads(a, &[TRANSFORMS]).unwrap();
    g.reads(b, &[TRANSFORMS]).unwrap();
    g.writes(c, &[TRANSFORMS]).unwrap();
    let plan = g.validate().unwrap();
    assert_eq!(plan.levels[0].len(), 2, "both readers in wave 0");
    assert_eq!(plan.levels[1], vec!["write_c".to_string()]);
}

#[test]
fn empty_graph_plans_and_runs() {
    let g = FrameGraph::new();
    let plan = g.validate().unwrap();
    assert_eq!(plan.node_count(), 0);
    assert_eq!(plan.critical_path_us, 0);
    let report = FrameGraph::new().run_inline().unwrap();
    assert!(report.panicked.is_empty());
    let sched = Scheduler::new(1);
    let (handle, _) = FrameGraph::new().submit(&sched).unwrap();
    handle.wait().unwrap();
    sched.shutdown();
}
