use tork_crowdvat::impostor::{grid_frame, octa_decode, octa_encode};
use tork_crowdvat::lod::{assign_budget, CrowdLod, LodSwitcher, LodThresholds};
use tork_crowdvat::vat::{interpolate, VatClip};

fn clip(looping: bool) -> VatClip {
    VatClip {
        frame_count: 20,
        fps: 10.0,
        looping,
        bounds_min: [-1.0, 0.0, -1.0],
        bounds_max: [1.0, 2.0, 1.0],
        texture_width: 512,
        texture_height: 20,
    }
}

#[test]
fn lod_thresholds_pick_tiers_by_distance() {
    let t = LodThresholds::default();
    assert_eq!(t.select_raw(5.0), CrowdLod::FullSkeleton);
    assert_eq!(t.select_raw(30.0), CrowdLod::Vat);
    assert_eq!(t.select_raw(100.0), CrowdLod::Impostor);
    assert_eq!(t.select_raw(500.0), CrowdLod::Culled);
}

#[test]
fn hysteresis_stops_boundary_flicker() {
    let mut sw = LodSwitcher::new(LodThresholds::default(), 10.0);
    assert_eq!(sw.current(), CrowdLod::FullSkeleton);
    // 16 m is past the 15 m boundary but inside the 2 m dead band.
    assert_eq!(sw.update(16.0), CrowdLod::FullSkeleton);
    assert_eq!(sw.update(18.0), CrowdLod::Vat);
    // Coming back: 14 m is raw-full but inside the dead band.
    assert_eq!(sw.update(14.0), CrowdLod::Vat);
    assert_eq!(sw.update(12.0), CrowdLod::FullSkeleton);
}

#[test]
fn budget_downgrades_far_agents_first() {
    let t = LodThresholds::default();
    // Costs: full 100, VAT 25, impostor 6. Budget 130.
    let agents = [(1, 5.0), (2, 10.0), (3, 20.0)];
    let assigned = assign_budget(&agents, &t, 130);
    let get = |id: u32| assigned.iter().find(|a| a.0 == id).unwrap().1;
    assert_eq!(get(1), CrowdLod::FullSkeleton);
    assert_eq!(get(2), CrowdLod::Vat);
    assert_eq!(get(3), CrowdLod::Culled);
    let total: u32 = assigned.iter().map(|a| a.1.cost()).sum();
    assert!(total <= 130);
    // Generous budget: everyone gets their distance tier.
    let rich = assign_budget(&agents, &t, 10_000);
    assert_eq!(rich[2].1, CrowdLod::Vat);
}

#[test]
fn vat_looping_sample_wraps() {
    let c = clip(true);
    assert!((c.duration_s() - 2.0).abs() < 1e-6);
    let s = c.sample(2.05); // 20.5 frames -> wraps to 0.5
    assert_eq!(s.frame_a, 0);
    assert_eq!(s.frame_b, 1);
    assert!((s.blend - 0.5).abs() < 1e-6);
    let mid = c.sample(0.55);
    assert_eq!((mid.frame_a, mid.frame_b), (5, 6));
}

#[test]
fn vat_non_looping_sample_clamps_at_end() {
    let c = clip(false);
    let end = c.sample(99.0);
    assert_eq!((end.frame_a, end.frame_b), (19, 19));
    assert_eq!(end.blend, 0.0);
    let start = c.sample(0.0);
    assert_eq!((start.frame_a, start.frame_b), (0, 1));
}

#[test]
fn vat_uv_and_decode_roundtrip_bounds() {
    let c = clip(true);
    let uv = c.uv(0, 0);
    assert!(uv[0] > 0.0 && uv[0] < 0.01 && uv[1] > 0.0 && uv[1] < 0.1);
    let uv2 = c.uv(511, 19);
    assert!(uv2[0] < 1.0 && uv2[1] < 1.0 && uv2[0] > uv[0]);
    assert_eq!(c.decode_position([0.0, 0.0, 0.0]), [-1.0, 0.0, -1.0]);
    assert_eq!(c.decode_position([1.0, 1.0, 1.0]), [1.0, 2.0, 1.0]);
    assert_eq!(c.decode_position([0.5, 0.5, 0.5]), [0.0, 1.0, 0.0]);
    assert_eq!(interpolate([0.0, 0.0, 0.0], [2.0, 4.0, 6.0], 0.25), [0.5, 1.0, 1.5]);
}

#[test]
fn octahedral_encode_decode_roundtrips() {
    let dirs = [
        [0.0, 1.0, 0.0],
        [0.0, -1.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 0.0, -1.0],
        [0.3, -0.5, 0.8],
        [-0.7, 0.2, -0.4],
    ];
    for d in dirs {
        let uv = octa_encode(d);
        assert!(uv[0] >= 0.0 && uv[0] <= 1.0 && uv[1] >= 0.0 && uv[1] <= 1.0);
        let back = octa_decode(uv);
        let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        for i in 0..3 {
            assert!(
                (back[i] - d[i] / l).abs() < 1e-5,
                "dir {d:?} axis {i}: {} vs {}",
                back[i],
                d[i] / l
            );
        }
    }
}

#[test]
fn impostor_grid_frame_picks_nearest_cell() {
    assert_eq!(grid_frame([0.0, 0.0], 8, 8), (0, 0));
    assert_eq!(grid_frame([1.0, 1.0], 8, 8), (7, 7));
    assert_eq!(grid_frame([0.5, 0.5], 8, 8), (4, 4));
    // Straight up encodes to the centre of UV space.
    let uv = octa_encode([0.0, 1.0, 0.0]);
    assert!((uv[0] - 0.5).abs() < 1e-6 && (uv[1] - 0.5).abs() < 1e-6);
}
