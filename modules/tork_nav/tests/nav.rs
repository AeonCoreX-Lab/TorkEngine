use tork_nav::{NavMesh, ObstacleShape, PathFollower, PathOptions, PathStatus, Vec2};

fn opts() -> PathOptions {
    PathOptions::default()
}

/// 64×64, cell 1, tile 16; vertical wall at x=32 with a gap at y=32.
fn walled_mesh() -> NavMesh {
    let mut mesh = NavMesh::new(64, 64, 1.0, Vec2::ZERO, 16);
    mesh.set_base_blocked_rect((32, 0), (32, 31), true);
    mesh.set_base_blocked_rect((32, 33), (32, 63), true);
    mesh.update_all();
    mesh
}

#[test]
fn open_grid_path_is_smoothed_to_endpoints() {
    let mesh = NavMesh::new(32, 32, 1.0, Vec2::ZERO, 8);
    let path = mesh
        .find_path(Vec2::new(2.5, 2.5), Vec2::new(29.5, 29.5), opts())
        .unwrap();
    assert_eq!(path.status, PathStatus::Complete);
    assert_eq!(path.waypoints.len(), 2, "straight diagonal needs no bends");
    assert_eq!(path.waypoints[0], Vec2::new(2.5, 2.5));
    assert_eq!(path.waypoints[1], Vec2::new(29.5, 29.5));
    assert!((path.cost - 27.0 * std::f32::consts::SQRT_2).abs() < 0.01);
}

#[test]
fn path_routes_through_wall_gap() {
    let mesh = walled_mesh();
    let path = mesh
        .find_path(Vec2::new(4.5, 4.5), Vec2::new(60.5, 60.5), opts())
        .unwrap();
    assert_eq!(path.status, PathStatus::Complete);
    assert!(
        path.cells.contains(&(32, 32)),
        "must pass through the only gap"
    );
    assert!(path
        .cells
        .iter()
        .all(|&(x, y)| mesh.is_walkable_cell(x, y)));
    // Smoothed segments are all line-clear.
    for pair in path.waypoints.windows(2) {
        assert!(mesh.line_clear(pair[0], pair[1]));
    }
    assert!(path.waypoints.len() < path.cells.len());
}

#[test]
fn no_corner_cutting() {
    let mut mesh = NavMesh::new(4, 4, 1.0, Vec2::ZERO, 2);
    mesh.set_base_blocked_rect((1, 0), (1, 0), true);
    mesh.set_base_blocked_rect((0, 1), (0, 1), true);
    mesh.update_all();
    // (0,0) -> (1,1) would cut the corner between two blocked cells.
    assert!(mesh
        .find_path(Vec2::new(0.5, 0.5), Vec2::new(1.5, 1.5), opts())
        .is_none());
    let partial = mesh
        .find_path(
            Vec2::new(0.5, 0.5),
            Vec2::new(1.5, 1.5),
            PathOptions {
                allow_partial: true,
                ..opts()
            },
        )
        .unwrap();
    assert_eq!(partial.status, PathStatus::Partial);
    assert_eq!(partial.cells, vec![(0, 0)]);
}

#[test]
fn obstacle_closes_gap_after_tile_rebuild_only() {
    let mut mesh = walled_mesh();
    let start = Vec2::new(4.5, 32.5);
    let goal = Vec2::new(60.5, 32.5);
    assert!(mesh.find_path(start, goal, opts()).is_some());
    let far_tile_rebuilds = mesh.tile_rebuild_count(0, 0);
    let gap_tile_rebuilds = mesh.tile_rebuild_count(2, 2);

    // Plug the gap. Until update() runs, queries use the stale tile.
    let plug = mesh.add_obstacle(ObstacleShape::rect(
        Vec2::new(32.0, 32.0),
        Vec2::new(33.0, 33.0),
    ));
    assert_eq!(mesh.pending_tiles(), 1, "only the gap tile is dirty");
    assert!(
        mesh.find_path(start, goal, opts()).is_some(),
        "stale tile still routes (documented TileCache semantics)"
    );

    assert_eq!(mesh.update(10), 1, "exactly one tile rebuilt");
    assert!(mesh.find_path(start, goal, opts()).is_none());
    let partial = mesh
        .find_path(
            start,
            goal,
            PathOptions {
                allow_partial: true,
                ..opts()
            },
        )
        .unwrap();
    assert_eq!(partial.status, PathStatus::Partial);
    assert!(partial.cells.last().unwrap().0 < 32, "stops at the wall");

    // Removing the obstacle reopens the gap after rebuild.
    assert!(mesh.remove_obstacle(plug));
    assert!(!mesh.remove_obstacle(plug), "double remove reports false");
    mesh.update_all();
    assert!(mesh.find_path(start, goal, opts()).is_some());

    // Untouched tiles were never rebuilt; the gap tile rebuilt
    // once per change (add + remove).
    assert_eq!(mesh.tile_rebuild_count(0, 0), far_tile_rebuilds);
    assert_eq!(mesh.tile_rebuild_count(2, 2), gap_tile_rebuilds + 2);
}

#[test]
fn update_budget_spreads_rebuilds() {
    let mut mesh = NavMesh::new(64, 64, 1.0, Vec2::ZERO, 16);
    // Spans the tile boundary at x=16 -> two dirty tiles.
    mesh.add_obstacle(ObstacleShape::rect(
        Vec2::new(15.0, 0.0),
        Vec2::new(17.0, 1.0),
    ));
    assert_eq!(mesh.pending_tiles(), 2);
    assert_eq!(mesh.update(1), 1);
    assert_eq!(mesh.pending_tiles(), 1);
    assert_eq!(mesh.update(1), 1);
    assert_eq!(mesh.pending_tiles(), 0);
    assert_eq!(mesh.update(1), 0);
    assert!(!mesh.is_walkable_cell(15, 0));
    assert!(!mesh.is_walkable_cell(16, 0));
    assert!(mesh.is_walkable_cell(17, 0));
}

#[test]
fn move_obstacle_dirties_old_and_new_tiles() {
    let mut mesh = NavMesh::new(64, 64, 1.0, Vec2::ZERO, 16);
    let id = mesh.add_obstacle(ObstacleShape::circle(Vec2::new(8.5, 8.5), 2.0));
    mesh.update_all();
    assert!(!mesh.is_walkable_cell(8, 8));
    assert!(mesh.move_obstacle(id, ObstacleShape::circle(Vec2::new(40.5, 40.5), 2.0)));
    assert_eq!(mesh.pending_tiles(), 2, "old tile + new tile");
    mesh.update_all();
    assert!(mesh.is_walkable_cell(8, 8), "old spot cleared");
    assert!(!mesh.is_walkable_cell(40, 40), "new spot blocked");
}

#[test]
fn area_cost_makes_path_detour() {
    let mut mesh = NavMesh::new(32, 16, 1.0, Vec2::ZERO, 8);
    // Expensive band across the direct route, open above/below.
    mesh.set_area_cost_rect((14, 4), (17, 11), 20.0);
    let path = mesh
        .find_path(Vec2::new(2.5, 8.5), Vec2::new(29.5, 8.5), opts())
        .unwrap();
    assert_eq!(path.status, PathStatus::Complete);
    assert!(
        path.cells
            .iter()
            .all(|&(x, y)| !(14..=17).contains(&x) || !(4..=11).contains(&y)),
        "path should detour around the expensive band: {:?}",
        path.cells
    );
}

#[test]
fn path_is_deterministic_and_obstacle_order_independent() {
    let build = |order: &[usize]| {
        let mut mesh = NavMesh::new(48, 48, 1.0, Vec2::ZERO, 16);
        let shapes = [
            ObstacleShape::circle(Vec2::new(16.5, 24.5), 5.0),
            ObstacleShape::rect(Vec2::new(28.0, 8.0), Vec2::new(34.0, 30.0)),
            ObstacleShape::circle(Vec2::new(24.5, 38.5), 4.0),
        ];
        for &i in order {
            mesh.add_obstacle(shapes[i]);
        }
        mesh.update_all();
        mesh.find_path(Vec2::new(2.5, 2.5), Vec2::new(45.5, 45.5), opts())
            .unwrap()
    };
    let a = build(&[0, 1, 2]);
    let b = build(&[2, 0, 1]);
    let c = build(&[0, 1, 2]);
    assert_eq!(a.cells, b.cells, "insertion order must not matter");
    assert_eq!(a.cells, c.cells, "repeat query must be identical");
    assert_eq!(a.waypoints, c.waypoints);
    assert_eq!(a.cost.to_bits(), c.cost.to_bits());
}

#[test]
fn start_and_goal_snap_out_of_blocked_cells() {
    let mut mesh = NavMesh::new(16, 16, 1.0, Vec2::ZERO, 8);
    mesh.add_obstacle(ObstacleShape::circle(Vec2::new(12.5, 12.5), 2.0));
    mesh.update_all();
    assert!(!mesh.is_walkable_world(Vec2::new(12.5, 12.5)));
    let path = mesh
        .find_path(Vec2::new(1.5, 1.5), Vec2::new(12.5, 12.5), opts())
        .unwrap();
    assert_eq!(path.status, PathStatus::Complete);
    let (gx, gy) = *path.cells.last().unwrap();
    assert!(mesh.is_walkable_cell(gx, gy));
    // Outside the grid: no snap, no path.
    assert!(mesh
        .find_path(Vec2::new(-5.0, 1.5), Vec2::new(1.5, 1.5), opts())
        .is_none());
}

#[test]
fn follower_feeds_crowd_hook_and_flags_replan() {
    let mut mesh = walled_mesh();
    let path = mesh
        .find_path(Vec2::new(4.5, 32.5), Vec2::new(60.5, 32.5), opts())
        .unwrap();
    let mut follower = PathFollower::new(&path, 0.6);
    assert!(!follower.needs_replan(&mesh));

    let goals = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let g = goals.clone();
    let mut hook = move |agent: usize, goal: Vec2| g.lock().unwrap().push((agent, goal));
    assert!(follower.apply(&mut hook, 7));
    assert_eq!(goals.lock().unwrap().len(), 1);
    assert_eq!(goals.lock().unwrap()[0].0, 7);

    // Teleport along the waypoints: follower advances and finishes.
    while let Some(target) = follower.current_target() {
        follower.advance(target);
    }
    assert!(follower.finished());
    assert!(!follower.apply(&mut hook, 7));

    // A fresh follower flags replan once a tile rebuilds.
    let path = mesh
        .find_path(Vec2::new(4.5, 32.5), Vec2::new(60.5, 32.5), opts())
        .unwrap();
    let follower = PathFollower::new(&path, 0.6);
    mesh.add_obstacle(ObstacleShape::circle(Vec2::new(10.5, 40.5), 2.0));
    assert!(!follower.needs_replan(&mesh), "not rebuilt yet");
    mesh.update_all();
    assert!(follower.needs_replan(&mesh));
}
