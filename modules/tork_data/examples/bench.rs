use std::time::Instant;
fn main() {
    let mut src = String::new();
    for i in 0..2000 {
        src.push_str(&format!(
            "species_{i} {{\n name:t=\"animal {i}\"\n speed:r={}.5\n legs:i=4\n diet {{ meat:r=1.0 }}\n}}\n",
            i % 30
        ));
    }
    let start = Instant::now();
    let blocks = tork_data::parse(&src).unwrap();
    let mut reg = tork_data::Registry::new();
    let changed = reg.load(blocks);
    println!(
        "BENCH templates={} parse_resolve_ms={:.2}",
        changed.len(),
        start.elapsed().as_secs_f64() * 1000.0
    );
    assert_eq!(changed.len(), 2000);
    println!("BENCH_OK");
}
