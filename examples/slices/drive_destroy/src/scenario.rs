//! Drive-and-destroy scenario: a simcade vehicle (tork_vehicle)
//! accelerates on mud, stamps wheel tracks into a deformation field
//! (tork_deform), then rams a Voronoi-fractured barrier
//! (tork_fracture) with damage scaled from its kinetic energy.
//! Fully deterministic: fixed dt, seeded fracture, no wall clock.

use tork_deform::{DeformField, Stamp, StampMode};
use tork_fracture::{fracture_box, random_seeds, Vec3};
use tork_vehicle::{DriverInput, Surface, Vehicle, VehicleConfig};

pub struct Report {
    pub top_speed_m_s: f32,
    pub distance_m: f32,
    pub heading_change_rad: f32,
    pub track_depth_m: f32,
    pub track_darkening: f32,
    pub chunks: usize,
    pub chunk_volume_m3: f32,
    pub bonds: usize,
    pub bonds_broken: usize,
    pub bodies_before: usize,
    pub bodies_after: usize,
    pub final_pos_bits: (u32, u32),
}

const DT: f32 = 1.0 / 60.0;

pub fn run() -> Report {
    // --- Drive phase: mud field, deform grid covering the course. ---
    let mut vehicle = Vehicle::new(VehicleConfig::default());
    vehicle.set_all_surfaces(Surface::Asphalt);
    let mut field = DeformField::new(256, 256, -30.0, -30.0, 220.0, 120.0);

    let start = vehicle.position;
    let mut prev = vehicle.position;
    let mut top_speed = 0.0f32;
    // 5 s full throttle on asphalt, then 3 s steering through mud
    // (surface switch mid-run; tracks stamp throughout, deepest in mud).
    let mut mud_sample = vehicle.position;
    for step in 0..(8 * 60) {
        if step == 5 * 60 {
            vehicle.set_all_surfaces(Surface::Mud);
        }
        let input = if step < 5 * 60 {
            DriverInput { throttle: 1.0, ..Default::default() }
        } else {
            DriverInput { throttle: 0.6, steer: 0.5, ..Default::default() }
        };
        vehicle.step(DT, input);
        top_speed = top_speed.max(vehicle.speed_m_s());
        // Stamp both wheel lines every step (vehicle plane x/y maps to
        // deform field x/z; lateral offset from heading).
        let (sin, cos) = vehicle.heading_rad.sin_cos();
        for side in [-0.8f32, 0.8] {
            let (ox, oz) = (-sin * side, cos * side);
            if step == 6 * 60 && side > 0.0 {
                mud_sample = tork_vehicle::Vec2::new(
                    vehicle.position.x + ox,
                    vehicle.position.y + oz,
                );
            }
            field.stamp_track(
                prev.x + ox, prev.y + oz,
                vehicle.position.x + ox, vehicle.position.y + oz,
                0.18, 0.06, 0.5,
            );
        }
        prev = vehicle.position;
    }
    let distance = (vehicle.position - start).length();
    // Sample the mud track where the car was one second into the mud.
    let track_depth = field.sample_height(mud_sample.x, mud_sample.y);
    let track_darkening = field.sample_darkening(mud_sample.x, mud_sample.y);
    assert!(field.take_dirty().is_some(), "deform field must report a dirty rect");

    // Impact scorch where the barrier will be hit.
    field.stamp(
        Stamp { x: vehicle.position.x, z: vehicle.position.y, radius: 1.2, depth: 0.15, darken: 0.9 },
        StampMode::Impact,
    );

    // --- Destroy phase: barrier fracture, damage from kinetic energy. ---
    let (min, max) = (Vec3::new(0.0, 0.0, 0.0), Vec3::new(4.0, 2.0, 0.6));
    let seeds = random_seeds(min, max, 64, 0x70B1);
    let mut barrier = fracture_box(min, max, &seeds, 40.0);
    let chunk_volume: f32 = barrier.chunks.iter().map(|c| c.volume).sum();
    let bodies_before = barrier.components().len();
    let impact_speed = vehicle.speed_m_s();
    let kinetic_j = 0.5 * vehicle.cfg.mass_kg * impact_speed * impact_speed;
    // Game-side tuning: 1 damage unit per 6 kJ at the impact point.
    let broken = barrier.apply_damage(
        Vec3::new(2.0, 1.0, 0.3),
        2.5,
        kinetic_j / 6000.0,
    );
    let bodies_after = barrier.components().len();

    // Brake to a stop so the slice ends in a settled state.
    for _ in 0..(6 * 60) {
        vehicle.step(DT, DriverInput { brake: 1.0, ..Default::default() });
        if vehicle.speed_m_s() < 0.05 {
            break;
        }
    }
    assert!(vehicle.speed_m_s() < 1.0, "vehicle stops, speed {}", vehicle.speed_m_s());

    Report {
        top_speed_m_s: top_speed,
        distance_m: distance,
        heading_change_rad: vehicle.heading_rad,
        track_depth_m: track_depth,
        track_darkening,
        chunks: barrier.chunks.len(),
        chunk_volume_m3: chunk_volume,
        bonds: barrier.bonds.len(),
        bonds_broken: broken,
        bodies_before,
        bodies_after,
        final_pos_bits: (vehicle.position.x.to_bits(), vehicle.position.y.to_bits()),
    }
}
