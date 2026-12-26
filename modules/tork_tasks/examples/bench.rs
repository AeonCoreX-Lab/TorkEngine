//! Small timing bench: `cargo run --release --example bench`
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;
use tork_tasks::{Priority, Scheduler, TaskGraph};

fn main() {
    let sched = Scheduler::new(4);
    println!("workers: {}", sched.worker_count());

    // Trivial-task throughput.
    let n = 100_000;
    let counter = Arc::new(AtomicU64::new(0));
    let t = Instant::now();
    let handles: Vec<_> = (0..n)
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
    let dt = t.elapsed();
    println!(
        "submit+run {n} trivial tasks: {:?} ({:.0} tasks/s)",
        dt,
        n as f64 / dt.as_secs_f64()
    );

    // parallel_for over 10M elements, chunk 4096.
    let data = Arc::new(vec![1u64; 10_000_000]);
    let t = Instant::now();
    let sum = sched
        .parallel_reduce(
            0..data.len(),
            4096,
            Priority::Normal,
            || 0u64,
            {
                let data = data.clone();
                move |i| data[i]
            },
            |a, b| a + b,
        )
        .unwrap();
    println!("parallel_reduce 10M u64: {:?} (sum {sum})", t.elapsed());

    // Wide graph: 1 root -> 1000 leaves -> 1 join.
    let t = Instant::now();
    let mut graph = TaskGraph::new();
    let root = graph.add(Priority::Normal, || {});
    let join = graph.add(Priority::Normal, || {});
    for _ in 0..1000 {
        let leaf = graph.add(Priority::Normal, || {});
        graph.depends_on(leaf, root).unwrap();
        graph.depends_on(join, leaf).unwrap();
    }
    graph.submit(&sched).unwrap().wait().unwrap();
    println!("graph 1002 nodes (root/1000 leaves/join): {:?}", t.elapsed());

    println!("stats: {:?}", sched.stats());
    sched.shutdown();
}
