//! Crowd hook: feed path waypoints to a steering/crowd system
//! (e.g. tork_crowd's ORCA agents) one goal at a time.
//!
//! tork_nav deliberately does not depend on tork_crowd; the hook is
//! a trait the engine implements in a few lines:
//!
//! ```ignore
//! impl CrowdHook for MyCrowd {
//!     fn set_goal(&mut self, agent: usize, goal: Vec2) {
//!         self.world.agents[agent].goal = goal; // tork_crowd Agent
//!     }
//! }
//! ```
//! Any `FnMut(usize, Vec2)` closure also works as a hook.

use crate::mesh::{NavMesh, Path};
use crate::vec2::Vec2;

pub trait CrowdHook {
    fn set_goal(&mut self, agent: usize, goal: Vec2);
}

impl<F: FnMut(usize, Vec2)> CrowdHook for F {
    fn set_goal(&mut self, agent: usize, goal: Vec2) {
        self(agent, goal)
    }
}

/// Walks an agent along a path's waypoints.
#[derive(Clone, Debug)]
pub struct PathFollower {
    waypoints: Vec<Vec2>,
    index: usize,
    arrive_radius: f32,
    mesh_version: u64,
}

impl PathFollower {
    pub fn new(path: &Path, arrive_radius: f32) -> Self {
        PathFollower {
            waypoints: path.waypoints.clone(),
            index: 0,
            arrive_radius: arrive_radius.abs(),
            mesh_version: path.mesh_version,
        }
    }

    pub fn current_target(&self) -> Option<Vec2> {
        self.waypoints.get(self.index).copied()
    }

    pub fn finished(&self) -> bool {
        self.index >= self.waypoints.len()
    }

    pub fn remaining(&self) -> usize {
        self.waypoints.len() - self.index
    }

    /// Advance past every waypoint within `arrive_radius` of `pos`;
    /// returns the new current target. The final waypoint uses the
    /// same radius — pass a small radius (or check distance to the
    /// goal yourself) if exact arrival matters.
    pub fn advance(&mut self, pos: Vec2) -> Option<Vec2> {
        while let Some(target) = self.current_target() {
            if pos.distance(target) <= self.arrive_radius {
                self.index += 1;
            } else {
                break;
            }
        }
        self.current_target()
    }

    /// True when tiles rebuilt (or area costs changed) since this
    /// path was computed and the agent has not arrived — the engine
    /// should replan. Conservative: any rebuild triggers it, not
    /// only rebuilds intersecting the remaining path.
    pub fn needs_replan(&self, mesh: &NavMesh) -> bool {
        !self.finished() && mesh.version() != self.mesh_version
    }

    /// Push the current target into the crowd system as the agent's
    /// goal. Returns false when the path is finished.
    pub fn apply<H: CrowdHook>(&self, hook: &mut H, agent: usize) -> bool {
        match self.current_target() {
            Some(target) => {
                hook.set_goal(agent, target);
                true
            }
            None => false,
        }
    }
}
