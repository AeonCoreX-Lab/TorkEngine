use tork_pcg::noise::{fbm, value_noise};
use tork_pcg::{Graph, NodeKind, PcgError, Value};

fn noise_node(seed: u64) -> NodeKind {
    NodeKind::NoiseField {
        seed,
        width: 32,
        depth: 32,
        cell: 1.0,
        origin: [0.0, 0.0],
        feature_size: 12.0,
        amplitude: 5.0,
        base_height: 0.0,
        octaves: 4,
    }
}

fn scatter_node(seed: u64, count: usize) -> NodeKind {
    NodeKind::Scatter { seed, count, area: ([0.0, 0.0], [31.0, 31.0]), min_distance: 0.0 }
}

#[test]
fn cycle_is_rejected() {
    let mut g = Graph::new();
    let a = g.add_node(NodeKind::Jitter { seed: 1, position_amount: 0.1, yaw_amount: 0.1, scale_range: (0.9, 1.1) });
    let b = g.add_node(NodeKind::Jitter { seed: 2, position_amount: 0.1, yaw_amount: 0.1, scale_range: (0.9, 1.1) });
    g.connect(a, b).unwrap();
    g.connect(b, a).unwrap();
    match g.evaluate() {
        Err(PcgError::Cycle { nodes }) => assert_eq!(nodes.len(), 2),
        other => panic!("expected cycle error, got {other:?}"),
    }
    // Self-loop too.
    let mut g2 = Graph::new();
    let s = g2.add_node(NodeKind::Merge);
    g2.connect(s, s).unwrap();
    assert!(matches!(g2.evaluate(), Err(PcgError::Cycle { .. })));
}

#[test]
fn scatter_is_deterministic_with_exact_count() {
    let build = || {
        let mut g = Graph::new();
        let s = g.add_node(scatter_node(42, 200));
        g.evaluate_output(s).unwrap()
    };
    let first = build();
    let second = build();
    assert_eq!(first, second, "same seed must give identical points");
    let points = first.as_points().unwrap();
    assert_eq!(points.len(), 200);
    for p in points {
        assert!((0.0..=31.0).contains(&p.position[0]));
        assert!((0.0..=31.0).contains(&p.position[2]));
    }
    // Different seed, different layout.
    let mut g = Graph::new();
    let s = g.add_node(scatter_node(43, 200));
    assert_ne!(g.evaluate_output(s).unwrap(), first);
}

#[test]
fn scatter_min_distance_respected() {
    let mut g = Graph::new();
    let s = g.add_node(NodeKind::Scatter {
        seed: 7,
        count: 60,
        area: ([0.0, 0.0], [40.0, 40.0]),
        min_distance: 3.0,
    });
    let points = g.evaluate_output(s).unwrap();
    let points = points.as_points().unwrap();
    assert_eq!(points.len(), 60);
    for i in 0..points.len() {
        for j in i + 1..points.len() {
            let dx = points[i].position[0] - points[j].position[0];
            let dz = points[i].position[2] - points[j].position[2];
            assert!(dx * dx + dz * dz >= 9.0 - 1e-6, "points {i},{j} too close");
        }
    }
}

#[test]
fn mask_threshold_filters_scatter() {
    let mut g = Graph::new();
    let noise = g.add_node(noise_node(9));
    let mask = g.add_node(NodeKind::MaskThreshold { threshold: 0.0, keep_above: true });
    let scatter = g.add_node(scatter_node(3, 300));
    g.connect(noise, mask).unwrap();
    g.connect(mask, scatter).unwrap();
    let outputs = g.evaluate().unwrap();

    let field = outputs[&mask].as_field().unwrap();
    let frac = field.masked_fraction();
    assert!(frac > 0.05 && frac < 0.95, "mask fraction {frac}");

    let points = outputs[&scatter].as_points().unwrap();
    assert_eq!(points.len(), 300);
    // Every scattered point sits in a kept (above-threshold) area and
    // on the terrain height.
    for p in points {
        assert!(field.sample_mask(p.position[0], p.position[2]));
        assert!((p.position[1] - field.sample_height(p.position[0], p.position[2])).abs() < 1e-5);
        assert!(p.height > -1.0, "height {} should be near/above threshold", p.height);
    }
}

#[test]
fn spline_spacing_is_roughly_uniform() {
    let mut g = Graph::new();
    let spline = g.add_node(NodeKind::SplinePath {
        control_points: vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [20.0, 0.0, 10.0], [30.0, 0.0, 10.0]],
        spacing: 2.0,
        include_end: true,
    });
    let value = g.evaluate_output(spline).unwrap();
    let points = value.as_points().unwrap();
    assert!(points.len() >= 12, "got {} points", points.len());
    assert_eq!(points.first().unwrap().position, [0.0, 0.0, 0.0]);
    assert_eq!(points.last().unwrap().position, [30.0, 0.0, 10.0]);
    for pair in points.windows(2) {
        let d = ((pair[1].position[0] - pair[0].position[0]).powi(2)
            + (pair[1].position[2] - pair[0].position[2]).powi(2))
        .sqrt();
        // Arc-length resampling: chord close to spacing, last hop may
        // be shorter because include_end appends the endpoint.
        assert!(d > 0.5 && d < 2.6, "hop {d}");
    }
}

#[test]
fn filter_by_height_and_slope() {
    let mut g = Graph::new();
    let noise = g.add_node(noise_node(11));
    let scatter = g.add_node(scatter_node(5, 500));
    let filter = g.add_node(NodeKind::Filter { min_height: -100.0, max_height: 100.0, max_slope_deg: 10.0 });
    g.connect(noise, scatter).unwrap();
    g.connect(scatter, filter).unwrap();
    let outputs = g.evaluate().unwrap();
    let all = outputs[&scatter].as_points().unwrap();
    let kept = outputs[&filter].as_points().unwrap();
    assert_eq!(all.len(), 500);
    assert!(kept.len() < all.len(), "slope filter should remove some");
    assert!(kept.iter().all(|p| p.slope_deg <= 10.0));

    // Height window that excludes everything.
    let mut g2 = Graph::new();
    let s2 = g2.add_node(scatter_node(5, 50));
    let f2 = g2.add_node(NodeKind::Filter { min_height: 10.0, max_height: 20.0, max_slope_deg: 90.0 });
    g2.connect(s2, f2).unwrap();
    assert_eq!(g2.evaluate_output(f2).unwrap().as_points().unwrap().len(), 0);
}

#[test]
fn jitter_deterministic_and_bounded_merge_concatenates() {
    let build = || {
        let mut g = Graph::new();
        let s1 = g.add_node(scatter_node(21, 40));
        let s2 = g.add_node(scatter_node(22, 25));
        let jitter = g.add_node(NodeKind::Jitter {
            seed: 99,
            position_amount: 0.5,
            yaw_amount: 0.3,
            scale_range: (0.8, 1.2),
        });
        let merge = g.add_node(NodeKind::Merge);
        g.connect(s1, jitter).unwrap();
        g.connect(jitter, merge).unwrap();
        g.connect(s2, merge).unwrap();
        g.evaluate().unwrap()
    };
    let a = build();
    let b = build();
    assert_eq!(a, b, "whole graph deterministic");

    let merged_id = 3;
    let merged = a[&merged_id].as_points().unwrap();
    assert_eq!(merged.len(), 65);
    // Jitter bounds relative to the unjittered scatter.
    let raw = a[&0].as_points().unwrap();
    let jittered = a[&2].as_points().unwrap();
    for (r, j) in raw.iter().zip(jittered) {
        assert!((j.position[0] - r.position[0]).abs() <= 0.5);
        assert!((j.position[2] - r.position[2]).abs() <= 0.5);
        assert!(j.yaw.abs() <= 0.3);
        assert!((0.8..=1.2).contains(&j.scale));
    }
}

#[test]
fn end_to_end_graph() {
    // Noise -> Mask -> Scatter -> Filter -> Jitter, merged with a
    // spline's points: the full production-style chain.
    let mut g = Graph::new();
    let noise = g.add_node(noise_node(1234));
    let mask = g.add_node(NodeKind::MaskThreshold { threshold: -1.0, keep_above: true });
    let scatter = g.add_node(scatter_node(77, 400));
    let filter = g.add_node(NodeKind::Filter { min_height: -1.0, max_height: 100.0, max_slope_deg: 35.0 });
    let jitter = g.add_node(NodeKind::Jitter { seed: 5, position_amount: 0.25, yaw_amount: 3.14, scale_range: (0.7, 1.4) });
    let spline = g.add_node(NodeKind::SplinePath {
        control_points: vec![[0.0, 0.0, 16.0], [15.0, 0.0, 16.0], [31.0, 0.0, 16.0]],
        spacing: 4.0,
        include_end: true,
    });
    let merge = g.add_node(NodeKind::Merge);
    g.connect(noise, mask).unwrap();
    g.connect(mask, scatter).unwrap();
    g.connect(scatter, filter).unwrap();
    g.connect(filter, jitter).unwrap();
    g.connect(jitter, merge).unwrap();
    g.connect(spline, merge).unwrap();

    let out = g.evaluate_output(merge).unwrap();
    let points = out.as_points().unwrap();
    assert!(points.len() > 100, "merged {}", points.len());
    // Deterministic across evaluations of a fresh identical graph is
    // covered elsewhere; here: re-evaluating the same graph matches.
    assert_eq!(g.evaluate_output(merge).unwrap(), Value::Points(points.to_vec()));
}

#[test]
fn type_and_arity_errors() {
    // Points fed into a field slot.
    let mut g = Graph::new();
    let s = g.add_node(scatter_node(1, 10));
    let m = g.add_node(NodeKind::MaskThreshold { threshold: 0.0, keep_above: true });
    g.connect(s, m).unwrap();
    assert!(matches!(g.evaluate(), Err(PcgError::TypeMismatch { .. })));

    // Missing input.
    let mut g2 = Graph::new();
    g2.add_node(NodeKind::MaskThreshold { threshold: 0.0, keep_above: true });
    assert!(matches!(g2.evaluate(), Err(PcgError::MissingInput { .. })));

    // Unknown node.
    let mut g3 = Graph::new();
    let n = g3.add_node(noise_node(1));
    assert!(matches!(g3.connect(n, 99), Err(PcgError::UnknownNode(99))));
    assert!(matches!(g3.evaluate_output(99), Err(PcgError::UnknownNode(99))));
}

#[test]
fn noise_is_deterministic_and_bounded() {
    for i in 0..200 {
        let x = i as f32 * 0.37;
        let y = i as f32 * 0.11;
        let n = value_noise(x, y, 42);
        assert!((0.0..1.0).contains(&n), "value noise {n}");
        assert_eq!(n, value_noise(x, y, 42));
        let f = fbm(x, y, 42, 5);
        assert!((-1.0..=1.0).contains(&f), "fbm {f}");
        assert_eq!(f, fbm(x, y, 42, 5));
    }
    assert_ne!(fbm(1.5, 2.5, 1, 4), fbm(1.5, 2.5, 2, 4));
}
