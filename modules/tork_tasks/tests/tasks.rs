use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use std::time::Duration;
use tork_tasks::{GraphError, Pin, Priority, Scheduler, TaskGraph};

#[test]
fn many_tasks_all_run() {
    let sched = Scheduler::new(4);
    let counter = Arc::new(AtomicU64::new(0));
    let handles: Vec<_> = (0..2_000)
        .map(|_| {
            let c = counter.clone();
            sched.submit(Priority::Normal, move || {
                c.fetch_add(1, Ordering::Relaxed);
            })
        })
        .collect();
    for h in &handles {
        h.wait().unwrap();
    }
    assert_eq!(counter.load(Ordering::Relaxed), 2_000);
    let stats = sched.stats();
    assert_eq!(stats.submitted, 2_000);
    assert_eq!(stats.completed, 2_000);
    assert_eq!(stats.panicked, 0);
    sched.shutdown();
}

#[test]
fn priority_order_is_respected() {
    // One worker, blocked by a gate task while we queue work behind
    // it; release order must be Critical > High > Normal > Low.
    let sched = Scheduler::new(1);
    let gate = Arc::new(Barrier::new(2));
    let g = gate.clone();
    let blocker = sched.submit(Priority::Critical, move || {
        g.wait();
    });
    std::thread::sleep(Duration::from_millis(50)); // worker is in the gate
    let order = Arc::new(Mutex::new(Vec::new()));
    let mut handles = Vec::new();
    for (prio, name) in [
        (Priority::Low, "low"),
        (Priority::Normal, "normal"),
        (Priority::Critical, "critical"),
        (Priority::High, "high"),
    ] {
        let o = order.clone();
        handles.push(sched.submit(prio, move || o.lock().unwrap().push(name)));
    }
    gate.wait();
    blocker.wait().unwrap();
    for h in &handles {
        h.wait().unwrap();
    }
    assert_eq!(
        *order.lock().unwrap(),
        vec!["critical", "high", "normal", "low"]
    );
    sched.shutdown();
}

#[test]
fn main_pinned_tasks_wait_for_pump_and_run_on_main() {
    let sched = Scheduler::new(2);
    let main_id = std::thread::current().id();
    let ran_on = Arc::new(Mutex::new(Vec::new()));
    let mut handles = Vec::new();
    for name in ["low", "high"] {
        let r = ran_on.clone();
        let prio = if name == "high" {
            Priority::High
        } else {
            Priority::Low
        };
        handles.push(sched.submit_pinned(Pin::Main, prio, move || {
            r.lock()
                .unwrap()
                .push((name, std::thread::current().id()));
        }));
    }
    std::thread::sleep(Duration::from_millis(80));
    assert!(ran_on.lock().unwrap().is_empty(), "ran before pump");
    assert_eq!(sched.pending_main(), 2);
    assert_eq!(sched.run_pinned_main(), 2);
    let ran = ran_on.lock().unwrap();
    assert_eq!(ran[0].0, "high", "priority order within main queue");
    assert!(ran.iter().all(|(_, id)| *id == main_id));
    for h in &handles {
        assert!(h.is_done());
    }
    sched.shutdown();
}

#[test]
fn worker_pinned_tasks_are_not_stolen() {
    let sched = Scheduler::new(2);
    // Block worker 1; a task pinned to it must not run on worker 0.
    let gate = Arc::new(Barrier::new(2));
    let g = gate.clone();
    let blocker = sched.submit_pinned(Pin::Worker(1), Priority::Critical, move || {
        g.wait();
    });
    std::thread::sleep(Duration::from_millis(50));
    let ran_on = Arc::new(Mutex::new(None));
    let r = ran_on.clone();
    let s2 = sched.clone();
    let pinned = sched.submit_pinned(Pin::Worker(1), Priority::Normal, move || {
        *r.lock().unwrap() = s2.current_worker();
    });
    std::thread::sleep(Duration::from_millis(80));
    assert!(!pinned.is_done(), "pinned task was stolen by worker 0");
    gate.wait();
    blocker.wait().unwrap();
    pinned.wait().unwrap();
    assert_eq!(*ran_on.lock().unwrap(), Some(1));
    sched.shutdown();
}

#[test]
fn idle_worker_steals_from_busy_worker() {
    let sched = Scheduler::new(2);
    let done = Arc::new(AtomicUsize::new(0));
    let s2 = sched.clone();
    let d = done.clone();
    // Parent runs on one worker and spawns children onto its own
    // deque, then blocks (no helping) — the other worker can only
    // make progress by stealing.
    let parent = sched.submit(Priority::Normal, move || {
        let children: Vec<_> = (0..16)
            .map(|_| {
                let d = d.clone();
                s2.submit(Priority::Normal, move || {
                    std::thread::sleep(Duration::from_millis(20));
                    d.fetch_add(1, Ordering::Relaxed);
                })
            })
            .collect();
        for c in &children {
            c.wait_blocking().unwrap();
        }
    });
    parent.wait_blocking().unwrap();
    assert_eq!(done.load(Ordering::Relaxed), 16);
    let stolen = sched.stats().stolen;
    assert!(stolen > 0, "expected stealing, stats: {:?}", sched.stats());
    sched.shutdown();
}

#[test]
fn graph_respects_dependencies() {
    let sched = Scheduler::new(4);
    let order = Arc::new(Mutex::new(Vec::new()));
    let mut graph = TaskGraph::new();
    let node = |graph: &mut TaskGraph, name: &'static str| {
        let o = order.clone();
        graph.add(Priority::Normal, move || o.lock().unwrap().push(name))
    };
    let a = node(&mut graph, "a");
    let b = node(&mut graph, "b");
    let c = node(&mut graph, "c");
    let d = node(&mut graph, "d");
    graph.depends_on(b, a).unwrap();
    graph.depends_on(c, a).unwrap();
    graph.depends_on(d, b).unwrap();
    graph.depends_on(d, c).unwrap();
    graph.submit(&sched).unwrap().wait().unwrap();
    let order = order.lock().unwrap();
    let pos = |n: &str| order.iter().position(|x| *x == n).unwrap();
    assert_eq!(order.len(), 4);
    assert!(pos("a") < pos("b") && pos("a") < pos("c"));
    assert!(pos("b") < pos("d") && pos("c") < pos("d"));
    sched.shutdown();
}

#[test]
fn graph_cycle_is_rejected_and_nothing_runs() {
    let sched = Scheduler::new(2);
    let ran = Arc::new(AtomicBool::new(false));
    let mut graph = TaskGraph::new();
    let r = ran.clone();
    let a = graph.add(Priority::Normal, move || r.store(true, Ordering::Relaxed));
    let b = graph.add(Priority::Normal, || {});
    graph.depends_on(a, b).unwrap();
    graph.depends_on(b, a).unwrap();
    assert_eq!(graph.submit(&sched).err(), Some(GraphError::Cycle));
    std::thread::sleep(Duration::from_millis(50));
    assert!(!ran.load(Ordering::Relaxed));

    let mut graph = TaskGraph::new();
    let a = graph.add(Priority::Normal, || {});
    assert_eq!(
        graph.depends_on(a, tork_tasks::NodeId(99)),
        Err(GraphError::UnknownNode(tork_tasks::NodeId(99)))
    );
    sched.shutdown();
}

#[test]
fn submit_after_waits_for_dependencies() {
    let sched = Scheduler::new(2);
    let value = Arc::new(AtomicU64::new(0));
    let v = value.clone();
    let first = sched.submit(Priority::Normal, move || {
        std::thread::sleep(Duration::from_millis(30));
        v.store(41, Ordering::Relaxed);
    });
    let v = value.clone();
    let second = sched.submit_after(&[first], Priority::Normal, move || {
        assert_eq!(v.load(Ordering::Relaxed), 41);
        v.store(42, Ordering::Relaxed);
    });
    second.wait().unwrap();
    assert_eq!(value.load(Ordering::Relaxed), 42);
    sched.shutdown();
}

#[test]
fn nested_submit_and_wait_does_not_deadlock_on_one_worker() {
    // The single worker blocks waiting for its child; only the
    // helping wait can run the child.
    let sched = Scheduler::new(1);
    let s2 = sched.clone();
    let outer = sched.submit(Priority::Normal, move || {
        let s3 = s2.clone();
        let inner = s2.submit(Priority::Normal, move || {
            let leaf = s3.submit(Priority::Normal, || {});
            leaf.wait().unwrap();
        });
        inner.wait().unwrap();
    });
    outer.wait().unwrap();
    sched.shutdown();
}

#[test]
fn panic_is_captured_and_dependents_still_run() {
    let sched = Scheduler::new(2);
    let bad = sched.submit(Priority::Normal, || panic!("boom"));
    assert!(bad.wait().is_err());
    // Worker survived:
    let ok = sched.submit(Priority::Normal, || {});
    ok.wait().unwrap();

    let ran = Arc::new(AtomicBool::new(false));
    let mut graph = TaskGraph::new();
    let a = graph.add(Priority::Normal, || panic!("graph boom"));
    let r = ran.clone();
    let b = graph.add(Priority::Normal, move || r.store(true, Ordering::Relaxed));
    graph.depends_on(b, a).unwrap();
    assert!(graph.submit(&sched).unwrap().wait().is_err());
    assert!(ran.load(Ordering::Relaxed), "dependent released after panic");
    assert!(sched.stats().panicked >= 2);
    sched.shutdown();
}

#[test]
fn parallel_for_covers_every_index_once() {
    let sched = Scheduler::new(4);
    let slots: Arc<Vec<AtomicUsize>> = Arc::new((0..10_000).map(|_| AtomicUsize::new(0)).collect());
    let s = slots.clone();
    sched
        .parallel_for(0..10_000, 64, Priority::Normal, move |i| {
            s[i].fetch_add(1, Ordering::Relaxed);
        })
        .unwrap();
    assert!(slots.iter().all(|v| v.load(Ordering::Relaxed) == 1));
    sched.shutdown();
}

#[test]
fn parallel_reduce_is_deterministic_across_worker_counts() {
    // f64 addition is not associative, so bit-identical results
    // across 1 vs 4 workers and repeated runs prove the ordered
    // chunk combine.
    let run = |workers: usize| -> u64 {
        let sched = Scheduler::new(workers);
        let value = sched
            .parallel_reduce(
                0..50_000,
                128,
                Priority::Normal,
                || 0.0f64,
                |i| 1.0 / (i as f64 + 1.0),
                |a, b| a + b,
            )
            .unwrap();
        sched.shutdown();
        value.to_bits()
    };
    let one = run(1);
    assert_eq!(one, run(4));
    assert_eq!(one, run(4));
    assert_eq!(one, run(2));
}

#[test]
#[should_panic(expected = "submit after shutdown")]
fn submit_after_shutdown_panics() {
    let sched = Scheduler::new(1);
    sched.shutdown();
    let _ = sched.submit(Priority::Normal, || {});
}
