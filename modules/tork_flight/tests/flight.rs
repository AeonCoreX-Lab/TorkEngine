use tork_flight::aero::{evaluate_all, AeroSurface, Vec3};
use tork_flight::atmosphere::AtmosphereParams;
use tork_flight::origin::FloatingOrigin;
use tork_flight::profile::flight_build_profile;

fn wing() -> AeroSurface {
    AeroSurface::wing(16.0, Vec3::ZERO)
}

#[test]
fn level_flight_lifts_up_and_drags_back() {
    // Body moving +X at 50 m/s through still air: air velocity -X.
    let r = wing().evaluate(Vec3::new(-50.0, 0.0, 0.0), 1.225);
    assert!(r.force.y > 0.0, "lift should point up, got {}", r.force.y);
    assert!(r.force.x < 0.0, "drag should oppose motion, got {}", r.force.x);
    assert!(r.aoa_rad.abs() < 1e-6);
    assert!(!r.stalled);
}

#[test]
fn lift_grows_with_aoa_before_stall() {
    let level = wing().evaluate(Vec3::new(-50.0, 0.0, 0.0), 1.225);
    // Velocity vector below the chord line: positive AoA.
    let pitched = wing().evaluate(Vec3::new(-50.0, 8.7, 0.0), 1.225);
    assert!(pitched.aoa_rad > 0.15);
    assert!(pitched.cl > level.cl);
    assert!(pitched.force.y > level.force.y);
}

#[test]
fn stall_drops_lift_and_raises_drag() {
    let w = wing();
    let (cl_stall, _) = w.lift_coefficient(w.stall_aoa_rad);
    let (cl_deep, stalled) = w.lift_coefficient(30.0_f32.to_radians());
    assert!(stalled);
    assert!(cl_deep < cl_stall, "post-stall CL {cl_deep} !< {cl_stall}");
    let cruise = w.evaluate(Vec3::new(-50.0, 0.0, 0.0), 1.225);
    // ~30 degrees AoA at similar speed.
    let stalled_r = w.evaluate(Vec3::new(-43.3, 25.0, 0.0), 1.225);
    assert!(stalled_r.stalled);
    assert!(stalled_r.cd > cruise.cd);
}

#[test]
fn zero_airspeed_zero_force_and_surfaces_sum() {
    let still = wing().evaluate(Vec3::ZERO, 1.225);
    assert_eq!(still.force, Vec3::ZERO);
    let surfaces = [
        AeroSurface::wing(16.0, Vec3::new(0.0, 0.0, 2.0)),
        AeroSurface::wing(16.0, Vec3::new(0.0, 0.0, -2.0)),
    ];
    let (force, torque) = evaluate_all(&surfaces, Vec3::new(-50.0, 0.0, 0.0), 1.225);
    let single = wing().evaluate(Vec3::new(-50.0, 0.0, 0.0), 1.225);
    assert!((force.y - 2.0 * single.force.y).abs() < 1.0);
    // Symmetric panels: roll torque cancels.
    assert!(torque.x.abs() < 1.0, "roll torque {}", torque.x);
}

#[test]
fn floating_origin_rebase_keeps_local_small_and_roundtrips() {
    let mut origin = FloatingOrigin::new(4096.0);
    let far = [1_000_000.0, 10_000.0, -500_000.0];
    assert!(origin.needs_rebase(far));
    let shift = origin.rebase_if_needed(far).expect("should rebase");
    assert!(shift[0] > 900_000.0);
    let local = origin.to_local(far);
    assert!(local[0].abs() < 1024.0 && local[2].abs() < 1024.0);
    let back = origin.to_world(local);
    for i in 0..3 {
        assert!((back[i] - far[i]).abs() < 0.01, "axis {i} drifted");
    }
    // Now settled: no further rebase for the same focus.
    assert!(origin.rebase_if_needed(far).is_none());
}

#[test]
fn atmosphere_density_decays_and_blue_scatters_most() {
    let atmo = AtmosphereParams::earth_like();
    let sea = atmo.rayleigh_beta_at(0.0);
    let high = atmo.rayleigh_beta_at(8500.0);
    assert!(sea[2] > sea[1] && sea[1] > sea[0], "blue > green > red");
    // One scale height up: ~1/e of sea level.
    assert!((high[2] / sea[2] - (-1.0_f32).exp()).abs() < 0.01);
    assert!(atmo.mie_beta_at(10_000.0) < atmo.mie_beta_at(0.0) * 0.01);
    let od = atmo.rayleigh_optical_depth_up(0.0);
    assert!(od[2] > od[0] && od[0] > 0.0);
}

#[test]
fn horizon_geometry_grows_with_altitude() {
    let atmo = AtmosphereParams::earth_like();
    let low = atmo.horizon_distance_m(2.0);
    let cruise = atmo.horizon_distance_m(10_000.0);
    assert!(low > 4_000.0 && low < 6_000.0, "eye-level horizon {low}");
    assert!(cruise > 300_000.0, "cruise horizon {cruise}");
    assert!(atmo.horizon_dip_rad(10_000.0) > atmo.horizon_dip_rad(2.0));
    assert!(atmo.curvature_drop_m(10_000.0) > 7.0);
    assert!(AtmosphereParams::phase_rayleigh(1.0) > 0.0);
    // Mie is strongly forward-scattering with g = 0.76.
    assert!(atmo.phase_mie(1.0) > atmo.phase_mie(-1.0) * 10.0);
}

#[test]
fn build_profile_keeps_externals_optional_and_off() {
    let profile = flight_build_profile();
    profile.validate().expect("shipped profile must validate");
    let jsbsim = profile.dep("JSBSim").expect("JSBSim recorded");
    assert!(jsbsim.optional && !jsbsim.default_enabled && jsbsim.verify_before_link);
    assert!(jsbsim.license_note.contains("LGPL"));
    let cesium = profile.dep("Cesium Native").expect("Cesium recorded");
    assert!(cesium.optional && !cesium.default_enabled && cesium.verify_before_link);
    assert!(cesium.license_note.contains("Apache-2.0"));
    assert_eq!(profile.default_physics, "Jolt");
    assert_eq!(profile.renderer_count, 1);
}
