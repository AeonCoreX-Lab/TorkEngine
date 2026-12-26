use tork_wanted::hpa::{build_cluster_graph, AbstractGraph};
use tork_wanted::perimeter::plan_perimeter;
use tork_wanted::wanted::WantedState;
use tork_wanted::witness::{Description, VehicleDesc, Witness, WitnessMemory};

fn desc() -> Description {
    Description {
        vehicle: Some(VehicleDesc { color: 3, kind: 7 }),
        clothing_color: 5,
        masked: false,
    }
}

#[test]
fn witness_out_of_range_or_invisible_reports_nothing() {
    let w = Witness::new([0.0, 0.0]);
    assert!(w.observe([200.0, 0.0], 1.0, 0.0).is_none());
    assert!(w.observe([10.0, 0.0], 0.05, 0.0).is_none());
    assert!(w.observe([10.0, 0.0], 1.0, 0.0).is_some());
}

#[test]
fn report_delay_grows_with_distance_and_poor_visibility() {
    let w = Witness::new([0.0, 0.0]);
    let near_clear = w.observe([5.0, 0.0], 1.0, 100.0).unwrap();
    let far_dim = w.observe([55.0, 0.0], 0.3, 100.0).unwrap();
    assert!(far_dim.report_at > near_clear.report_at);
    assert!(far_dim.confidence < near_clear.confidence);
    assert!(near_clear.report_at > 100.0, "never instant");
}

#[test]
fn description_memory_decays_and_matches() {
    let mut mem = WitnessMemory::new(desc(), 1.0, 0.0);
    assert!((mem.match_score(&desc()) - 1.0).abs() < 1e-6);
    // Wrong vehicle colour: partial match.
    let mut other = desc();
    other.vehicle = Some(VehicleDesc { color: 9, kind: 7 });
    assert!(mem.match_score(&other) < 1.0 && mem.match_score(&other) > 0.0);
    // On foot (no vehicle) after a vehicle was seen: worse.
    let mut walker = desc();
    walker.vehicle = None;
    assert!(mem.match_score(&walker) < mem.match_score(&other));
    // Confidence halves after one half-life.
    let c = mem.decay_to(60.0, 60.0);
    assert!((c - 0.5).abs() < 1e-6);
    assert!(mem.match_score(&desc()) < 0.6);
}

#[test]
fn masked_suspect_matches_worse() {
    let mut masked_desc = desc();
    masked_desc.masked = true;
    masked_desc.vehicle = None;
    let mem = WitnessMemory::new(masked_desc, 1.0, 0.0);
    let mut suspect = masked_desc;
    suspect.masked = false;
    assert!(mem.match_score(&suspect) < 1.0);
}

#[test]
fn wanted_escalates_through_levels() {
    let mut wanted = WantedState::new();
    assert_eq!(wanted.level(), 0);
    wanted.add_heat(15.0, 0.0);
    assert_eq!(wanted.level(), 1);
    wanted.add_heat(50.0, 1.0); // heat 65
    assert_eq!(wanted.level(), 3);
    wanted.add_heat(500.0, 2.0);
    assert_eq!(wanted.level(), 5);
    assert!(WantedState::pursuit_units(5) > WantedState::pursuit_units(1));
    assert_eq!(WantedState::pursuit_units(0), 0);
}

#[test]
fn wanted_decays_only_after_grace_unseen() {
    let mut wanted = WantedState::new();
    wanted.add_heat(65.0, 0.0);
    // Seen: no decay.
    wanted.tick(5.0, 5.0, true);
    assert_eq!(wanted.heat(), 65.0);
    // Unseen but inside the 10 s grace: still no decay.
    wanted.tick(12.0, 7.0, false);
    assert_eq!(wanted.heat(), 65.0);
    // Unseen past grace: decays, level eventually drops.
    for i in 0..20 {
        wanted.tick(20.0 + i as f64, 1.0, false);
    }
    assert!(wanted.heat() < 65.0);
    assert!(wanted.level() < 3);
}

#[test]
fn perimeter_radius_grows_and_units_sit_on_ring() {
    let plan = plan_perimeter([100.0, 50.0], 10.0, 12.0, 4, 20.0, 0.0);
    assert!((plan.radius_m - 120.0).abs() < 1e-6);
    assert_eq!(plan.unit_positions.len(), 4);
    for p in &plan.unit_positions {
        let d = ((p[0] - 100.0).powi(2) + (p[1] - 50.0).powi(2)).sqrt();
        assert!((d - 120.0).abs() < 0.01, "unit off ring: {d}");
    }
    // Minimum radius floors a fresh search.
    let fresh = plan_perimeter([0.0, 0.0], 0.0, 12.0, 4, 20.0, 0.0);
    assert_eq!(fresh.radius_m, 20.0);
    // Many units: inner ring appears.
    let big = plan_perimeter([0.0, 0.0], 10.0, 12.0, 12, 20.0, 0.0);
    assert_eq!(big.unit_positions.len(), 12);
    let inner = big
        .unit_positions
        .iter()
        .filter(|p| (p[0].powi(2) + p[1].powi(2)).sqrt() < 100.0)
        .count();
    assert_eq!(inner, 4);
    assert!(big.search_area_km2() > 0.04);
}

#[test]
fn abstract_graph_picks_cheaper_route() {
    let mut g = AbstractGraph::new();
    let a = g.add_node([0.0, 0.0]);
    let b = g.add_node([10.0, 0.0]);
    let c = g.add_node([5.0, 5.0]);
    let isolated = g.add_node([99.0, 99.0]);
    g.add_edge(a, b, 10.0);
    g.add_edge(a, c, 3.0);
    g.add_edge(c, b, 3.0);
    assert_eq!(g.shortest_cost(a, b), Some(6.0));
    assert_eq!(g.shortest_cost(a, isolated), None);
    assert_eq!(g.shortest_cost(a, a), Some(0.0));
}

#[test]
fn cluster_graph_connects_open_grid_and_respects_walls() {
    // 8x8 open grid, 4-cell clusters -> 2x2 abstract nodes.
    let open = vec![true; 64];
    let cg = build_cluster_graph(&open, 8, 8, 4);
    assert_eq!(cg.graph.nodes.len(), 4);
    assert!(cg.cost_between_cells((0, 0), (7, 7)).is_some());
    // Solid wall down column x=4: left and right clusters split.
    let mut walled = vec![true; 64];
    for y in 0..8 {
        walled[y * 8 + 4] = false;
    }
    let cg2 = build_cluster_graph(&walled, 8, 8, 4);
    assert!(cg2.cost_between_cells((0, 0), (7, 0)).is_none());
    assert!(cg2.cost_between_cells((0, 0), (0, 7)).is_some());
}
