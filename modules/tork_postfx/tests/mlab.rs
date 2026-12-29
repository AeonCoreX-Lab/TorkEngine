use tork_postfx::mlab::{descriptor, resolve_pixel, Fragment, MlabParams, MomentBuffer};

fn frag(depth: f32, alpha: f32, color: [f32; 3]) -> Fragment {
    Fragment {
        depth,
        alpha,
        color,
    }
}

/// Ground truth: front-to-back sorted alpha compositing.
fn sorted_reference(fragments: &[Fragment], background: [f32; 3]) -> [f32; 3] {
    let mut sorted: Vec<Fragment> = fragments.to_vec();
    sorted.sort_by(|a, b| a.depth.partial_cmp(&b.depth).unwrap());
    let mut out = [0.0f32; 3];
    let mut transmittance = 1.0f32;
    for f in &sorted {
        for c in 0..3 {
            out[c] += f.color[c] * f.alpha * transmittance;
        }
        transmittance *= 1.0 - f.alpha;
    }
    for c in 0..3 {
        out[c] += background[c] * transmittance;
    }
    out
}

fn assert_close(a: [f32; 3], b: [f32; 3], tol: f32, what: &str) {
    for c in 0..3 {
        assert!(
            (a[c] - b[c]).abs() <= tol,
            "{what} channel {c}: {a:?} vs {b:?}"
        );
    }
}

#[test]
fn empty_and_single_layer_are_exact() {
    let p = MlabParams::default();
    assert!(!p.enabled, "optional tier off by default");
    assert_close(
        resolve_pixel(&p, &[], [0.2, 0.4, 0.6]),
        [0.2, 0.4, 0.6],
        1e-6,
        "empty",
    );
    let one = [frag(5.0, 0.5, [1.0, 0.0, 0.0])];
    assert_close(
        resolve_pixel(&p, &one, [0.0, 0.0, 1.0]),
        sorted_reference(&one, [0.0, 0.0, 1.0]),
        1e-5,
        "single",
    );
}

#[test]
fn two_and_three_layers_match_sorted_and_ignore_order() {
    let p = MlabParams::default();
    let layers = [
        frag(2.0, 0.4, [1.0, 0.2, 0.1]),
        frag(6.0, 0.6, [0.1, 0.9, 0.3]),
        frag(20.0, 0.3, [0.2, 0.3, 1.0]),
    ];
    let bg = [0.9, 0.85, 0.8];
    let expected = sorted_reference(&layers, bg);
    assert_close(resolve_pixel(&p, &layers, bg), expected, 2e-3, "3-layer");
    let shuffled = [layers[2], layers[0], layers[1]];
    assert_close(
        resolve_pixel(&p, &shuffled, bg),
        resolve_pixel(&p, &layers, bg),
        1e-5,
        "order independence",
    );
    assert_close(
        resolve_pixel(&p, &layers[..2], bg),
        sorted_reference(&layers[..2], bg),
        2e-3,
        "2-layer",
    );
}

#[test]
fn many_layers_stay_close_and_bounded() {
    let p = MlabParams::default();
    // Foliage-like stack: 8 translucent layers.
    let layers: Vec<Fragment> = (0..8)
        .map(|i| {
            frag(
                2.0 + i as f32 * 1.7,
                0.25,
                [0.1 + 0.08 * i as f32, 0.7, 0.15],
            )
        })
        .collect();
    let bg = [0.6, 0.75, 0.9];
    let got = resolve_pixel(&p, &layers, bg);
    let expected = sorted_reference(&layers, bg);
    assert_close(got, expected, 0.06, "8-layer approximation");
    assert!(got.iter().all(|v| v.is_finite() && *v >= 0.0 && *v <= 1.05));
    // Near-opaque front layer hides everything behind it.
    let opaque = [
        frag(1.0, 0.999, [1.0, 0.0, 0.0]),
        frag(3.0, 0.9, [0.0, 1.0, 0.0]),
    ];
    let out = resolve_pixel(&p, &opaque, [0.0, 0.0, 1.0]);
    assert!(out[0] > 0.99 && out[1] < 0.01 && out[2] < 0.01, "{out:?}");
}

#[test]
fn buffer_resolve_params_and_descriptor() {
    let p = MlabParams {
        enabled: true,
        ..MlabParams::default()
    };
    assert!(p.validate().is_ok());
    assert!(MlabParams {
        near: 10.0,
        far: 1.0,
        ..p
    }
    .validate()
    .is_err());
    let d = descriptor(&p, 1920, 1080).unwrap();
    assert_eq!(d.moment_channels, 6);
    assert_eq!(d.bytes_per_pixel, 24);
    assert_eq!(d.workgroups_x, 240);

    let mut buf = MomentBuffer::new(4, 2).unwrap();
    let f = frag(4.0, 0.5, [1.0, 0.0, 0.0]);
    buf.accumulate(&p, 1, 0, &f);
    buf.accumulate(&p, 99, 99, &f); // out of frame: ignored
    let bg = vec![[0.0, 0.0, 1.0]; 8];
    let out = buf.resolve(&p, &[(1, 0, f)], &bg);
    assert_close(out[1], [0.5, 0.0, 0.5], 1e-4, "buffer pixel");
    assert_close(out[0], [0.0, 0.0, 1.0], 1e-6, "untouched pixel");
    buf.clear();
    assert_eq!(buf.pixel(1, 0).unwrap().total_absorbance(), 0.0);
    assert!(MomentBuffer::new(0, 2).is_err());
}
