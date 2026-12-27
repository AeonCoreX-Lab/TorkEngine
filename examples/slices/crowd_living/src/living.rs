//! Living-crowd scenario: tork_nav A* paths (with a dynamic obstacle
//! closing one door mid-run, forcing replans) feed waypoints to
//! tork_crowd ORCA agents crossing through a walled hall.
//! Deterministic: fixed dt, seeded layout, no wall clock in the sim.

use tork_crowd::{Agent, Bounds, CrowdSettings, CrowdWorld, Obstacle, Vec2 as CrowdVec2};
use tork_nav::{NavMesh, ObstacleShape, PathFollower, PathOptions, PathStatus, Vec2 as NavVec2};

pub struct Report {
    pub agents: usize,
    pub arrived: usize,
    pub sim_seconds: f32,
    pub replans: usize,
    pub paths_complete: usize,
    pub min_gap_m: f32,
}

const W: usize = 100;
const H: usize = 60;
const DT: f32 = 0.05;

fn nav(p: CrowdVec2) -> NavVec2 {
    NavVec2::new(p.x, p.y)
}
fn crowd(p: NavVec2) -> CrowdVec2 {
    CrowdVec2::new(p.x, p.y)
}

fn build_mesh() -> NavMesh {
    let mut mesh = NavMesh::new(W, H, 1.0, NavVec2::new(0.0, 0.0), 10);
    // Vertical wall at x=50 with two wide doors (y 11..19, 41..49).
    mesh.set_base_blocked_rect((50, 0), (50, 10), true);
    mesh.set_base_blocked_rect((50, 20), (50, 40), true);
    mesh.set_base_blocked_rect((50, 50), (50, 59), true);
    mesh.update_all();
    mesh
}

pub fn run() -> Report {
    let mut mesh = build_mesh();
    let mut world = CrowdWorld::new(CrowdSettings::default());
    world.bounds = Some(Bounds::new(CrowdVec2::new(0.5, 0.5), CrowdVec2::new(99.5, 59.5)));
    // Static pillars the ORCA layer (not the navmesh) must avoid.
    for &(x, y) in &[(30.0, 30.0), (70.0, 30.0), (30.0, 12.0), (70.0, 48.0)] {
        world.add_obstacle(Obstacle::new(CrowdVec2::new(x, y), 1.5));
    }

    // 120 agents each way, mirrored goals so flows cross at the doors.
    let mut finals: Vec<CrowdVec2> = Vec::new();
    let mut followers: Vec<PathFollower> = Vec::new();
    let mut paths_complete = 0usize;
    for side in 0..2 {
        for i in 0..120usize {
            let col = (i % 10) as f32;
            let row = (i / 10) as f32;
            let start = if side == 0 {
                CrowdVec2::new(4.0 + col * 1.6, 5.0 + row * 4.5)
            } else {
                CrowdVec2::new(96.0 - col * 1.6, 5.0 + row * 4.5)
            };
            let goal = if side == 0 {
                CrowdVec2::new(96.0 - col * 1.6, 54.5 - row * 4.5)
            } else {
                CrowdVec2::new(4.0 + col * 1.6, 54.5 - row * 4.5)
            };
            let path = mesh
                .find_path(nav(start), nav(goal), PathOptions::default())
                .expect("path exists through a door");
            if path.status == PathStatus::Complete {
                paths_complete += 1;
            }
            let follower = PathFollower::new(&path, 1.4);
            let first = follower.current_target().map(crowd).unwrap_or(goal);
            world.add_agent(Agent::new(start, first, 0.3, 1.4));
            finals.push(goal);
            followers.push(follower);
        }
    }
    let agents = world.agents.len();

    let mut replans = 0usize;
    let mut door_closed = false;
    let mut steps = 0usize;
    let mut arrived = 0usize;
    for step in 0..3600 {
        steps = step + 1;
        // At t=10 s a dynamic obstacle closes the lower door; the
        // tiled navmesh rebuilds only dirty tiles, followers flag
        // stale paths, and unfinished agents replan through door two.
        if !door_closed && step == 200 {
            mesh.add_obstacle(ObstacleShape::circle(NavVec2::new(50.5, 15.5), 3.0));
            mesh.update_all();
            door_closed = true;
            for i in 0..agents {
                if followers[i].needs_replan(&mesh) {
                    if let Some(path) = mesh.find_path(
                        nav(world.agents[i].pos),
                        nav(finals[i]),
                        PathOptions::default(),
                    ) {
                        if path.status == PathStatus::Complete {
                            followers[i] = PathFollower::new(&path, 1.4);
                            replans += 1;
                        }
                    }
                }
            }
        }
        // Feed each follower's current waypoint as the ORCA goal.
        for i in 0..agents {
            let pos = world.agents[i].pos;
            followers[i].advance(nav(pos));
            world.agents[i].goal = match followers[i].current_target() {
                Some(t) => crowd(t),
                None => finals[i],
            };
        }
        world.step(DT);
        arrived = (0..agents)
            .filter(|&i| world.agents[i].pos.distance(finals[i]) <= 1.5)
            .count();
        if arrived == agents {
            break;
        }
    }

    Report {
        agents,
        arrived,
        sim_seconds: steps as f32 * DT,
        replans,
        paths_complete,
        min_gap_m: world.min_pair_gap(),
    }
}
