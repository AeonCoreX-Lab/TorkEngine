//! Exact-CSG smoke test; only with `manifold-ffi` linked
//! against the pinned Manifold source build.
#![cfg(feature = "manifold-ffi")]

use tork_modeling::manifold_ffi::Solid;

#[test]
fn exact_booleans_and_mesh_roundtrip() {
    let a = Solid::cube([2.0, 2.0, 2.0]).unwrap();
    assert!((a.volume() - 8.0).abs() < 1e-9, "cube volume {}", a.volume());
    let b = Solid::cube([2.0, 2.0, 2.0])
        .unwrap()
        .translate([1.0, 0.0, 0.0])
        .unwrap();
    let union = a.union(&b).unwrap();
    assert!((union.volume() - 12.0).abs() < 1e-9, "union {}", union.volume());
    let diff = a.difference(&b).unwrap();
    assert!((diff.volume() - 4.0).abs() < 1e-9, "diff {}", diff.volume());
    let inter = a.intersection(&b).unwrap();
    assert!((inter.volume() - 4.0).abs() < 1e-9, "inter {}", inter.volume());

    let sphere = Solid::sphere(1.0).unwrap();
    let v = sphere.volume();
    assert!(v > 2.5 && v < 4.19, "sphere volume {v}"); // default circular quality is coarse

    let mesh = union.to_mesh().unwrap();
    assert!(mesh.triangle_count() > 0);
    assert!((mesh.volume() - 12.0).abs() < 1e-4, "mesh volume {}", mesh.volume());
    let back = Solid::from_mesh(&mesh).unwrap();
    assert!((back.volume() - 12.0).abs() < 1e-6, "roundtrip {}", back.volume());
    println!("MANIFOLD_NATIVE_OK union=12 diff=4 inter=4 sphere={v:.3}");
}
