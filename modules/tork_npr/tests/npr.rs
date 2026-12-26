use tork_npr::*;

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

#[test]
fn two_tone_flips_at_threshold() {
    let ramp = TwoTone { threshold: 0.5, softness: 0.0, shadow_level: 0.5 };
    assert!(approx(ramp.shade(0.0), 0.5));
    assert!(approx(ramp.shade(0.49), 0.5));
    assert!(approx(ramp.shade(1.0), 1.0));
    // Soft edge is monotonic and passes through the midpoint.
    let soft = TwoTone { softness: 0.1, ..ramp };
    assert!(soft.shade(0.4) < soft.shade(0.5));
    assert!(soft.shade(0.5) < soft.shade(0.6));
    assert!(approx(soft.lit_factor(0.5), 0.5));
}

#[test]
fn three_tone_indices_and_monotonic_shade() {
    let ramp = ThreeTone::default();
    assert_eq!(ramp.tone_index(0.0), 0);
    assert_eq!(ramp.tone_index(0.45), 1);
    assert_eq!(ramp.tone_index(1.0), 2);
    let mut prev = -1.0;
    for i in 0..=20 {
        let s = ramp.shade(i as f32 / 20.0);
        assert!(s >= prev, "shade must be monotonic");
        prev = s;
    }
    assert!(approx(ramp.shade(1.0), 1.0));
    // Inverted thresholds are sanitised, not panicking / inverted.
    let bad = ThreeTone { threshold_dark: 0.8, threshold_lit: 0.2, ..ramp };
    assert!(bad.shade(0.0) <= bad.shade(1.0));
}

#[test]
fn half_lambert_endpoints() {
    let n = Vec3::new(0.0, 0.0, 1.0);
    assert!(approx(half_lambert(n, n), 1.0));
    assert!(approx(half_lambert(n, Vec3::new(0.0, 0.0, -1.0)), 0.0));
    assert!(approx(half_lambert(n, Vec3::new(1.0, 0.0, 0.0)), 0.5));
    assert!(half_lambert(Vec3::ZERO, Vec3::ZERO).is_finite());
}

#[test]
fn sdf_face_shadow_sweeps_with_light() {
    let face = SdfFaceShadow { softness: 0.0, ..Default::default() };
    // Light ahead: everything lit. Light behind: everything shadow.
    assert!(approx(face.lit_factor(0.9, 1.0), 1.0));
    assert!(approx(face.lit_factor(0.1, -1.0), 0.0));
    // Light at 90 degrees: threshold 0.5 splits the gradient.
    assert!(approx(face.lit_factor(0.25, 0.0), 1.0));
    assert!(approx(face.lit_factor(0.75, 0.0), 0.0));
    // Near-vertical light fades the SDF term out toward lit.
    assert!(face.shade(0.9, -1.0, 1.0) > face.shade(0.9, -1.0, 0.0));
    // Mirroring: right-side light samples the flipped U.
    assert_eq!(SdfFaceShadow::side_for_light(Vec3::new(1.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)), FaceSide::Right);
    assert!(approx(SdfFaceShadow::sample_u(0.2, FaceSide::Right), 0.8));
    assert!(approx(SdfFaceShadow::sample_u(0.2, FaceSide::Left), 0.2));
}

#[test]
fn rim_peaks_at_silhouette_and_gates_by_light() {
    let rim = RimLight::default();
    let n = Vec3::new(0.0, 0.0, 1.0);
    let facing = rim.factor(n, Vec3::new(0.0, 0.0, 1.0), n);
    let edge = rim.factor(Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 1.0), Vec3::new(1.0, 0.0, 0.0));
    assert!(approx(facing, 0.0));
    assert!(edge > 0.3);
    // Shadow-side gating: rim on the unlit edge only when gate = -1.
    let unlit_edge_n = Vec3::new(1.0, 0.0, 0.0);
    let light = Vec3::new(-1.0, 0.0, 0.0);
    let lit_gated = rim.factor(unlit_edge_n, Vec3::new(0.0, 0.0, 1.0), light);
    let shadow_gated = RimLight { light_gate: -1.0, ..rim }
        .factor(unlit_edge_n, Vec3::new(0.0, 0.0, 1.0), light);
    assert!(shadow_gated > lit_gated);
}

#[test]
fn outline_constant_screen_width_scales_and_clamps() {
    let o = Outline::default(); // width 0.01 at 3 m, clamp [0.002, 0.05]
    assert!(approx(o.width_at(3.0), 0.01));
    assert!(approx(o.width_at(6.0), 0.02));
    assert!(approx(o.width_at(0.1), 0.002)); // min clamp
    assert!(approx(o.width_at(100.0), 0.05)); // max clamp
    let fixed = Outline { constant_screen_width: false, ..o };
    assert!(approx(fixed.width_at(100.0), 0.01));
    // Pixel-width helper: doubling distance doubles world width.
    let near = Outline::width_for_pixels(2.0, 2.0, 1080.0, 1.0);
    let far = Outline::width_for_pixels(2.0, 4.0, 1080.0, 1.0);
    assert!(approx(far, near * 2.0));
    // Extrusion moves along the normal.
    let p = o.extrude(Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, 0.0, -3.0));
    assert!(p.y > 0.0 && approx(p.x, 0.0));
}

#[test]
fn hair_band_peaks_when_half_vector_perpendicular_to_strand() {
    let hair = HairHighlight::default();
    // Strand vertical, view+light from the front: half-vector is
    // perpendicular to the strand -> inside the band.
    let peak = hair.factor(Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, 0.0, 1.0), Vec3::new(0.0, 0.0, 1.0));
    // Strand pointing at the camera/light: axis = 1, outside band.
    let off = hair.factor(Vec3::new(0.0, 0.0, 1.0), Vec3::new(0.0, 0.0, 1.0), Vec3::new(0.0, 0.0, 1.0));
    assert!(peak > 0.5);
    assert!(approx(off, 0.0));
}

#[test]
fn interior_mapping_faces_and_uv() {
    // Straight into the room: back wall, centred UV.
    let hit = trace_room(Vec3::new(0.0, 0.0, -0.5), Vec3::new(0.0, 0.0, 1.0)).unwrap();
    assert_eq!(hit.face, RoomFace::Back);
    assert!(approx(hit.uv.0, 0.5) && approx(hit.uv.1, 0.5));
    assert!(approx(hit.distance, 1.0));
    // Steeply sideways: hits the side wall first.
    let side = trace_room(Vec3::new(0.0, 0.0, -0.5), Vec3::new(1.0, 0.0, 0.2)).unwrap();
    assert_eq!(side.face, RoomFace::Right);
    // Steeply down: floor.
    let floor = trace_room(Vec3::new(0.0, 0.0, -0.5), Vec3::new(0.0, -1.0, 0.2)).unwrap();
    assert_eq!(floor.face, RoomFace::Floor);
    // Ray leaving through the window: no interior face.
    assert!(trace_room(Vec3::new(0.0, 0.0, -0.5), Vec3::new(0.0, 0.0, -1.0)).is_none());
    for h in [hit, side, floor] {
        assert!((0.0..=1.0).contains(&h.uv.0) && (0.0..=1.0).contains(&h.uv.1));
    }
}

#[test]
fn interior_room_choice_is_deterministic_and_in_atlas() {
    assert_eq!(room_for_window(3, 7, 42, 8), room_for_window(3, 7, 42, 8));
    let rooms: Vec<u32> = (0..16).map(|x| room_for_window(x, 0, 42, 8)).collect();
    assert!(rooms.iter().all(|r| *r < 8));
    assert!(rooms.iter().collect::<std::collections::HashSet<_>>().len() > 1, "neighbours should vary");
    assert_eq!(room_for_window(0, 0, 0, 0), 0);
    let uv = atlas_uv((0.5, 0.5), 5, 4, 2); // cell (1,1) of 4x2
    assert!(approx(uv.0, 1.5 / 4.0) && approx(uv.1, 1.5 / 2.0));
    let hit = sample_room(Vec3::new(0.0, 0.0, -0.5), Vec3::new(0.0, 0.0, 1.0), 3, 7, 42, 8).unwrap();
    assert_eq!(hit.room, room_for_window(3, 7, 42, 8));
}

#[test]
fn nan_inputs_never_produce_nan_colours() {
    let nan = f32::NAN;
    let base = Rgb::new(0.8, 0.4, 0.2);
    let c = TwoTone::default().shade_color(base, Rgb::new(0.2, 0.2, 0.6), nan);
    assert!(c.r.is_finite() && c.g.is_finite() && c.b.is_finite());
    assert!(ThreeTone::default().shade(nan).is_finite());
    assert!(SdfFaceShadow::default().shade(nan, nan, nan).is_finite());
    assert!(Outline::default().width_at(nan).is_finite());
}
