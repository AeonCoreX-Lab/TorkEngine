use std::collections::BTreeSet;
use tork_city::*;

#[test]
fn city_generation_is_deterministic_per_seed() {
    let cfg = CityConfig { seed: 42, ..Default::default() };
    let a = generate_city(cfg);
    let b = generate_city(cfg);
    assert_eq!(a, b, "same seed must produce the identical city");
    let c = generate_city(CityConfig { seed: 43, ..cfg });
    assert_ne!(a.blocks, c.blocks, "different seed, different city");
    assert_eq!(a.blocks.len(), 64);
    assert!(a.building_count() > 100);
}

#[test]
fn parks_have_no_buildings_and_centre_is_taller() {
    let city = generate_city(CityConfig { seed: 9, blocks_x: 12, blocks_z: 12, ..Default::default() });
    for block in &city.blocks {
        if matches!(block.land_use, LandUse::Park | LandUse::Plaza) {
            assert!(block.buildings.is_empty());
        }
        for b in &block.buildings {
            assert!(b.height > 0.0 && b.floors >= 1);
            // Footprint stays inside its block (with jitter margin).
            assert!((b.center.x - block.center.x).abs() <= 30.0);
            assert!((b.center.z - block.center.z).abs() <= 30.0);
        }
    }
    let centre_max = city
        .blocks
        .iter()
        .filter(|b| (4..8).contains(&b.ix) && (4..8).contains(&b.iz))
        .flat_map(|b| b.buildings.iter().map(|x| x.height))
        .fold(0.0, f32::max);
    let edge_max = city
        .blocks
        .iter()
        .filter(|b| b.ix == 0 || b.iz == 0 || b.ix == 11 || b.iz == 11)
        .flat_map(|b| b.buildings.iter().map(|x| x.height))
        .fold(0.0, f32::max);
    assert!(centre_max > edge_max, "centre {centre_max} vs edge {edge_max}");
}

#[test]
fn lane_graph_shape_and_right_hand_offset() {
    let cfg = CityConfig::default(); // 8x8 blocks -> 9x9 intersections
    let g = LaneGraph::from_city(&cfg, 3.5, 13.9);
    assert_eq!(g.nodes.len(), 81);
    // Horizontal segments: 9 rows * 8, vertical: 9 cols * 8, x2 directions.
    assert_eq!(g.edges.len(), (72 + 72) * 2);
    // Opposite directions are offset to opposite sides of centreline.
    let east = g.edges.iter().find(|e| e.from == g.node_id(0, 0) && e.to == g.node_id(1, 0)).unwrap();
    let west = g.edges.iter().find(|e| e.from == g.node_id(1, 0) && e.to == g.node_id(0, 0)).unwrap();
    assert!((east.start.z - west.end.z).abs() > 6.0, "lanes must be separated");
    assert!((east.length - cfg.pitch()).abs() < 0.01);
    assert_eq!(east.axis, Axis::EastWest);
}

#[test]
fn routing_finds_manhattan_path() {
    let cfg = CityConfig::default();
    let g = LaneGraph::from_city(&cfg, 3.5, 13.9);
    let route = g.route(g.node_id(0, 0), g.node_id(8, 8)).unwrap();
    assert_eq!(route.len(), 16);
    // Route is connected head-to-tail.
    for pair in route.windows(2) {
        assert_eq!(pair[0].to, pair[1].from);
    }
    let pts = LaneGraph::route_waypoints(&route);
    assert_eq!(pts.len(), 17);
    assert_eq!(g.route(g.node_id(0, 0), g.node_id(0, 0)).unwrap().len(), 0);
    assert!(g.route(0, 9999).is_none());
}

#[test]
fn signal_cycle_phases() {
    let s = SignalTiming::default(); // 20 green, 3 yellow, 1 all-red
    assert_eq!(s.cycle_length(), 48.0);
    assert_eq!(s.phase_at(0.0), SignalPhase::NorthSouthGreen);
    assert_eq!(s.phase_at(21.0), SignalPhase::NorthSouthYellow);
    assert_eq!(s.phase_at(23.5), SignalPhase::AllRed);
    assert_eq!(s.phase_at(24.0), SignalPhase::EastWestGreen);
    assert_eq!(s.phase_at(48.0), SignalPhase::NorthSouthGreen, "cycle wraps");
    assert!(s.can_go(Axis::NorthSouth, 5.0, false));
    assert!(!s.can_go(Axis::EastWest, 5.0, false));
    assert!(!s.can_go(Axis::NorthSouth, 21.0, false), "yellow: stop if uncommitted");
    assert!(s.can_go(Axis::NorthSouth, 21.0, true), "yellow: go if committed");
    assert_eq!(s.time_until_green(Axis::NorthSouth, 5.0), 0.0);
    assert!((s.time_until_green(Axis::EastWest, 5.0) - 19.0).abs() < 1e-6);
    // Offset shifts the phase.
    let shifted = SignalTiming { offset: 24.0, ..s };
    assert_eq!(shifted.phase_at(0.0), SignalPhase::EastWestGreen);
}

#[test]
fn traffic_agent_drives_route_and_arrives() {
    let cfg = CityConfig::default();
    let g = LaneGraph::from_city(&cfg, 3.5, 13.9);
    let route = g.route(g.node_id(0, 0), g.node_id(3, 0)).unwrap();
    let pts = LaneGraph::route_waypoints(&route);
    let mut agent = TrafficAgent::new(pts, 12.0);
    let mut arrived = false;
    for _ in 0..60 * 60 {
        if agent.step(1.0 / 60.0, None, None) {
            arrived = true;
            break;
        }
        assert!(agent.speed <= 12.0 + 1e-6);
    }
    assert!(arrived && agent.arrived);
    assert!(agent.remaining() < 0.01);
    assert!(agent.progress > 200.0, "3 pitches = 222 m, got {}", agent.progress);
}

#[test]
fn traffic_agent_brakes_for_red_light_and_leader() {
    let route = vec![Vec2::ZERO, Vec2::new(200.0, 0.0)];
    let mut agent = TrafficAgent::new(route.clone(), 14.0);
    agent.speed = 14.0;
    // Stop line 30 m ahead: must come to rest before it.
    for _ in 0..60 * 20 {
        agent.step(1.0 / 60.0, None, Some(30.0 - agent.progress));
        if agent.speed < 0.05 {
            break;
        }
    }
    assert!(agent.progress < 30.0, "stopped past the line: {}", agent.progress);
    assert!(agent.progress > 20.0, "stopped absurdly early: {}", agent.progress);
    // Leader gap: follower must not rear-end a stopped leader.
    let mut leader = TrafficAgent::new(route.clone(), 0.0);
    leader.progress = 60.0;
    leader.position = Vec2::new(60.0, 0.0);
    let mut follower = TrafficAgent::new(route, 14.0);
    follower.speed = 14.0;
    for _ in 0..60 * 30 {
        let gap = leader_gap(&follower, &leader, 4.5);
        follower.step(1.0 / 60.0, Some(gap), None);
        assert!(leader_gap(&follower, &leader, 4.5) > -0.5, "collision");
        if follower.speed < 0.05 {
            break;
        }
    }
    assert!(follower.progress > 40.0, "follower should close up behind leader");
}

#[test]
fn pedestrian_density_and_crossing_gate() {
    assert_eq!(density_speed_factor(0.0), 1.0);
    assert_eq!(density_speed_factor(FREE_FLOW_DENSITY), 1.0);
    assert!(density_speed_factor(3.0) < 0.6);
    assert_eq!(density_speed_factor(JAM_DENSITY), 0.0);
    assert!((density_in_area(10, 20.0) - 0.5).abs() < 1e-6);
    // Route: walk to kerb, cross road, continue.
    let route = vec![
        PedWaypoint::walk(Vec2::ZERO),
        PedWaypoint::walk(Vec2::new(5.0, 0.0)),
        PedWaypoint::crossing(Vec2::new(15.0, 0.0)),
        PedWaypoint::walk(Vec2::new(20.0, 0.0)),
    ];
    let mut ped = Pedestrian::new(route, 1.4);
    // Signal red: waits at the kerb (x = 5), does not cross.
    for _ in 0..60 * 10 {
        ped.step(1.0 / 60.0, 0.0, false);
    }
    assert!(ped.waiting);
    assert!((ped.position.x - 5.0).abs() < 0.01);
    // Signal green: crosses and arrives.
    let mut arrived = false;
    for _ in 0..60 * 30 {
        if ped.step(1.0 / 60.0, 0.0, true) {
            arrived = true;
            break;
        }
    }
    assert!(arrived);
    // Crowding slows a pedestrian measurably.
    let mut crowded = Pedestrian::new(
        vec![PedWaypoint::walk(Vec2::ZERO), PedWaypoint::walk(Vec2::new(50.0, 0.0))],
        1.4,
    );
    let mut free = crowded.clone();
    for _ in 0..60 * 5 {
        crowded.step(1.0 / 60.0, 3.0, true);
        free.step(1.0 / 60.0, 0.0, true);
    }
    assert!(crowded.position.x < free.position.x * 0.8);
}

#[test]
fn vertical_streaming_selects_layers_and_prioritises() {
    let cfg = StreamingConfig::default(); // radius 2, -1..+2 layers
    let cells = cfg.select_cells(0.0, 0.0, 0.0);
    assert_eq!(cells.len(), 5 * 5 * 4);
    assert!(cells.iter().all(|c| (-1..=2).contains(&c.y)));
    // Focus cell first, same-layer neighbours before other layers.
    assert_eq!(cells[0], CellCoord { x: 0, y: 0, z: 0 });
    let first_other_layer = cells.iter().position(|c| c.y != 0).unwrap();
    let last_ring1_same_layer = cells
        .iter()
        .rposition(|c| c.y == 0 && c.x.abs().max(c.z.abs()) <= 1)
        .unwrap();
    assert!(last_ring1_same_layer < first_other_layer || first_other_layer > 8);
    // High up: layers follow the focus (penthouse, not basement).
    let high = cfg.select_cells(0.0, 120.0, 0.0); // layer 10
    assert!(high.iter().all(|c| (9..=12).contains(&c.y)));
    // Negative coordinates floor correctly.
    assert_eq!(cfg.cell_of(-1.0, -1.0, -1.0), CellCoord { x: -1, y: -1, z: -1 });
}

#[test]
fn streaming_diff_loads_and_unloads() {
    let cfg = StreamingConfig { radius_cells: 1, layers_below: 0, layers_above: 0, ..Default::default() };
    let loaded: BTreeSet<CellCoord> = cfg.select_cells(0.0, 0.0, 0.0).into_iter().collect();
    assert_eq!(loaded.len(), 9);
    // Move one cell east: 3 new cells load, 3 old unload.
    let desired = cfg.select_cells(cfg.cell_size, 0.0, 0.0);
    let (to_load, to_unload) = streaming_diff(&loaded, &desired);
    assert_eq!(to_load.len(), 3);
    assert_eq!(to_unload.len(), 3);
    assert!(to_load.iter().all(|c| c.x == 2));
    assert!(to_unload.iter().all(|c| c.x == -1));
    // No movement: empty diff.
    let (l, u) = streaming_diff(&loaded, &cfg.select_cells(0.0, 0.0, 0.0));
    assert!(l.is_empty() && u.is_empty());
}
