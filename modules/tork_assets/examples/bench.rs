use std::time::Instant;
use tork_assets::{content_hash, Asset, AssetGraph};
fn main() {
    // 10k assets: texture -> material -> mesh -> prefab chains.
    let mut g = AssetGraph::new();
    for i in 0..2500 {
        let tex = format!("tex/{i}.png");
        let mat = format!("mat/{i}.mat");
        let mesh = format!("mesh/{i}.glb");
        let prefab = format!("prefab/{i}.prefab");
        for (path, deps) in [
            (tex.clone(), vec![]),
            (mat.clone(), vec![tex]),
            (mesh.clone(), vec![mat]),
            (prefab, vec![mesh]),
        ] {
            g.register(Asset { hash: content_hash(path.as_bytes()),
                kind: "bench".into(), path, deps });
        }
    }
    let start = Instant::now();
    let order = g.cook_order().unwrap();
    let order_ms = start.elapsed().as_secs_f64() * 1000.0;
    let start = Instant::now();
    let hit = g.affected(&["tex/42.png"]).unwrap();
    let affected_ms = start.elapsed().as_secs_f64() * 1000.0;
    println!("BENCH assets={} cook_order_ms={:.2} affected={} affected_ms={:.3}",
        order.len(), order_ms, hit.len(), affected_ms);
    assert_eq!(hit.len(), 4);
    println!("BENCH_OK");
}
