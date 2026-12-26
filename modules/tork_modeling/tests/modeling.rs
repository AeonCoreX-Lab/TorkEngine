use std::f32::consts::PI;
use tork_modeling::primitives::{box_mesh, cone, cylinder, sphere};
use tork_modeling::{extract_auto, extrude_polygon, lathe, Sdf, Transform};

fn approx(a: f32, b: f32, tol: f32) -> bool { (a - b).abs() <= tol }

#[test]
fn box_volume_bounds_closed() {
    let m = box_mesh([2.0, 3.0, 4.0]);
    m.validate().unwrap();
    assert!(approx(m.signed_volume(), 24.0, 1e-4), "vol {}", m.signed_volume());
    let b = m.bounds();
    assert_eq!(b.min, [-1.0, -1.5, -2.0]);
    assert_eq!(b.max, [1.0, 1.5, 2.0]);
    assert_eq!(m.triangle_count(), 12);
    // Box corners are duplicated per face, so edge-sharing check is
    // not applicable; area is exact instead.
    assert!(approx(m.surface_area(), 2.0 * (2.0 * 3.0 + 3.0 * 4.0 + 2.0 * 4.0), 1e-4));
}

#[test]
fn sphere_cylinder_cone_volumes() {
    let s = sphere(1.0, 64, 48);
    s.validate().unwrap();
    let exact = 4.0 / 3.0 * PI;
    assert!(approx(s.signed_volume(), exact, exact * 0.01), "sphere {}", s.signed_volume());
    let b = s.bounds();
    assert!(approx(b.max[1], 1.0, 1e-6) && approx(b.min[1], -1.0, 1e-6));

    let c = cylinder(0.5, 2.0, 64);
    c.validate().unwrap();
    let exact = PI * 0.25 * 2.0;
    assert!(approx(c.signed_volume(), exact, exact * 0.01), "cyl {}", c.signed_volume());

    let k = cone(1.0, 3.0, 64);
    k.validate().unwrap();
    let exact = PI * 3.0 / 3.0;
    assert!(approx(k.signed_volume(), exact, exact * 0.01), "cone {}", k.signed_volume());
    assert!(approx(k.bounds().max[1], 1.5, 1e-6));
}

#[test]
fn transform_translate_scale_rotate_mirror() {
    let m = box_mesh([1.0, 1.0, 1.0]);
    let moved = m.translated([10.0, 0.0, -2.0]);
    assert!(approx(moved.signed_volume(), 1.0, 1e-5));
    assert!(approx(moved.bounds().center()[0], 10.0, 1e-6));

    let scaled = m.transformed(&Transform::scaling([2.0, 1.0, 1.0]));
    assert!(approx(scaled.signed_volume(), 2.0, 1e-5));

    let rotated = m.transformed(&Transform::rotation([0.0, 1.0, 0.0], PI / 4.0));
    assert!(approx(rotated.signed_volume(), 1.0, 1e-4));
    // Rotated unit box footprint diagonal is sqrt(2).
    assert!(approx(rotated.bounds().size()[0], std::f32::consts::SQRT_2, 1e-4));

    let mirrored = m.transformed(&Transform::scaling([-1.0, 1.0, 1.0]));
    assert!(mirrored.signed_volume() > 0.0, "mirror keeps outward winding");
    assert!(approx(mirrored.volume(), 1.0, 1e-5));
}

#[test]
fn extrusion_square_and_l_shape() {
    let square = [[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]];
    let m = extrude_polygon(&square, 3.0).unwrap();
    m.validate().unwrap();
    assert!(approx(m.signed_volume(), 12.0, 1e-4), "vol {}", m.signed_volume());
    assert!(approx(m.bounds().max[2], 3.0, 1e-6));

    // CW winding input must produce the same outward result.
    let mut cw = square;
    cw.reverse();
    let m2 = extrude_polygon(&cw, 3.0).unwrap();
    assert!(approx(m2.signed_volume(), 12.0, 1e-4));

    // Concave L: area 3 (2x2 minus 1x1), depth 2 -> volume 6.
    let l = [[0.0, 0.0], [2.0, 0.0], [2.0, 1.0], [1.0, 1.0], [1.0, 2.0], [0.0, 2.0]];
    let m3 = extrude_polygon(&l, 2.0).unwrap();
    m3.validate().unwrap();
    assert!(approx(m3.signed_volume(), 6.0, 1e-4), "L vol {}", m3.signed_volume());

    assert!(extrude_polygon(&[[0.0, 0.0], [1.0, 0.0]], 1.0).is_err());
    assert!(extrude_polygon(&square, 0.0).is_err());
}

#[test]
fn lathe_cylinder_and_vase() {
    // Profile of a radius-1, height-2 cylinder.
    let m = lathe(&[[1.0, -1.0], [1.0, 1.0]], 64).unwrap();
    m.validate().unwrap();
    let exact = PI * 2.0;
    assert!(approx(m.signed_volume(), exact, exact * 0.01), "lathe cyl {}", m.signed_volume());

    // Vase: axis to axis, bulging profile.
    let vase = lathe(&[[0.0, 0.0], [0.8, 0.2], [1.0, 1.0], [0.5, 1.8], [0.0, 2.0]], 48).unwrap();
    vase.validate().unwrap();
    assert!(vase.signed_volume() > 1.0, "vase vol {}", vase.signed_volume());
    assert!(approx(vase.bounds().max[1], 2.0, 1e-6));

    assert!(lathe(&[[1.0, 0.0]], 16).is_err());
    assert!(lathe(&[[-1.0, 0.0], [1.0, 1.0]], 16).is_err());
}

#[test]
fn sdf_eval_and_boolean_signs() {
    let ball = Sdf::sphere_at([0.0, 0.0, 0.0], 1.0);
    assert!(approx(ball.eval([0.0, 0.0, 0.0]), -1.0, 1e-6));
    assert!(approx(ball.eval([2.0, 0.0, 0.0]), 1.0, 1e-6));
    assert!(ball.contains([0.5, 0.0, 0.0]) && !ball.contains([1.5, 0.0, 0.0]));

    let cube = Sdf::box_at([0.0, 0.0, 0.0], [2.0, 2.0, 2.0]);
    assert!(approx(cube.eval([0.0, 0.0, 0.0]), -1.0, 1e-6));
    assert!(approx(cube.eval([3.0, 0.0, 0.0]), 2.0, 1e-6));

    let cyl = Sdf::cylinder_at([0.0, 0.0, 0.0], 0.5, 2.0);
    assert!(cyl.contains([0.0, 0.9, 0.0]) && !cyl.contains([0.0, 1.1, 0.0]));
    assert!(!cyl.contains([0.6, 0.0, 0.0]));

    let cap = Sdf::capsule([-1.0, 0.0, 0.0], [1.0, 0.0, 0.0], 0.5);
    assert!(cap.contains([1.4, 0.0, 0.0]) && !cap.contains([1.6, 0.0, 0.0]));
    assert!(cap.contains([0.0, 0.4, 0.0]) && !cap.contains([0.0, 0.6, 0.0]));

    // Difference: point inside both is removed.
    let cut = ball.clone().difference(Sdf::sphere_at([0.8, 0.0, 0.0], 0.8));
    assert!(!cut.contains([0.8, 0.0, 0.0]));
    assert!(cut.contains([-0.8, 0.0, 0.0]));

    // Intersection keeps only the overlap.
    let inter = ball.clone().intersection(Sdf::box_at([0.5, 0.0, 0.0], [2.0, 2.0, 2.0]));
    assert!(inter.contains([0.5, 0.0, 0.0]) && !inter.contains([-0.9, 0.0, 0.0]));

    // Smooth union bulges: its field is <= hard union everywhere,
    // and strictly less in the blend region between two spheres.
    let a = Sdf::sphere_at([-0.8, 0.0, 0.0], 0.7);
    let b = Sdf::sphere_at([0.8, 0.0, 0.0], 0.7);
    let hard = a.clone().union(b.clone());
    let smooth = a.smooth_union(b, 0.6);
    assert!(smooth.eval([0.0, 0.0, 0.0]) < hard.eval([0.0, 0.0, 0.0]));
    assert!(smooth.eval([0.0, 3.0, 0.0]) <= hard.eval([0.0, 3.0, 0.0]) + 1e-6);
}

#[test]
fn extracted_boolean_meshes_have_real_volumes() {
    let ball = Sdf::sphere_at([0.0, 0.0, 0.0], 1.0);
    let whole = extract_auto(&ball, 40);
    whole.validate().unwrap();
    assert!(!whole.is_empty());
    let exact = 4.0 / 3.0 * PI;
    assert!(approx(whole.signed_volume(), exact, exact * 0.05),
        "extracted sphere {}", whole.signed_volume());
    assert!(whole.is_closed(), "extracted sphere should be watertight");

    // Difference removes a chunk: volume strictly smaller, still closed.
    let cut = ball.clone().difference(Sdf::sphere_at([0.9, 0.0, 0.0], 0.9));
    let cut_mesh = extract_auto(&cut, 40);
    cut_mesh.validate().unwrap();
    assert!(cut_mesh.signed_volume() > 0.5);
    assert!(cut_mesh.signed_volume() < whole.signed_volume() - 0.3,
        "cut {} vs whole {}", cut_mesh.signed_volume(), whole.signed_volume());
    assert!(cut_mesh.is_closed());

    // Union of two separated spheres: ~twice one sphere.
    let two = Sdf::sphere_at([-1.2, 0.0, 0.0], 0.8)
        .union(Sdf::sphere_at([1.2, 0.0, 0.0], 0.8));
    let two_mesh = extract_auto(&two, 48);
    two_mesh.validate().unwrap();
    let expected = 2.0 * 4.0 / 3.0 * PI * 0.8f32.powi(3);
    assert!(approx(two_mesh.signed_volume(), expected, expected * 0.06),
        "union {} vs {expected}", two_mesh.signed_volume());
    assert!(two_mesh.is_closed());

    // Intersection is smaller than either operand.
    let inter = ball.intersection(Sdf::box_at([0.6, 0.0, 0.0], [2.0, 4.0, 4.0]));
    let inter_mesh = extract_auto(&inter, 40);
    assert!(inter_mesh.signed_volume() > 0.5);
    assert!(inter_mesh.signed_volume() < whole.signed_volume());
}

#[test]
fn extracted_mesh_indices_valid_and_normals_unit() {
    let shape = Sdf::box_at([0.0, 0.0, 0.0], [1.6, 1.6, 1.6])
        .difference(Sdf::cylinder_at([0.0, 0.0, 0.0], 0.45, 3.0));
    let m = extract_auto(&shape, 36);
    m.validate().unwrap();
    assert!(m.triangle_count() > 100);
    assert!(m.indices.iter().all(|&i| (i as usize) < m.vertex_count()));
    for n in &m.normals {
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        assert!(approx(l, 1.0, 1e-3), "normal length {l}");
    }
    // Box minus through-hole: less than the box, more than half of it.
    let box_vol = 1.6f32.powi(3);
    assert!(m.signed_volume() < box_vol && m.signed_volume() > box_vol * 0.5,
        "drilled box {}", m.signed_volume());
}
