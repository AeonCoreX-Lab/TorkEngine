//! Directed lane graph over the city grid's intersections.
//! Each road segment carries two directed lanes (one per
//! direction), offset to the right of the road centreline for
//! right-hand traffic. Routing is Dijkstra over lane length.

use crate::geom::Vec2;
use crate::grid::CityConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    /// Traffic flowing along Z (north-south road).
    NorthSouth,
    /// Traffic flowing along X (east-west road).
    EastWest,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LaneEdge {
    pub from: u32,
    pub to: u32,
    /// Lane-centre endpoints (already offset from road centreline).
    pub start: Vec2,
    pub end: Vec2,
    pub length: f32,
    pub axis: Axis,
    pub speed_limit: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LaneGraph {
    /// Intersection centres, indexed `iz * (blocks_x+1) + ix`.
    pub nodes: Vec<Vec2>,
    pub edges: Vec<LaneEdge>,
    pub nodes_x: u32,
    pub nodes_z: u32,
}

impl LaneGraph {
    pub fn node_id(&self, ix: u32, iz: u32) -> u32 {
        iz * self.nodes_x + ix
    }

    /// Build from a city config. `lane_offset` is the distance
    /// from road centreline to lane centre (about a quarter of the
    /// road width for one lane each way).
    pub fn from_city(config: &CityConfig, lane_offset: f32, speed_limit: f32) -> Self {
        let nodes_x = config.blocks_x + 1;
        let nodes_z = config.blocks_z + 1;
        let mut nodes = Vec::new();
        for iz in 0..nodes_z {
            for ix in 0..nodes_x {
                nodes.push(config.intersection(ix as i32, iz as i32));
            }
        }
        let mut graph = Self { nodes, edges: Vec::new(), nodes_x, nodes_z };
        let offset = lane_offset.abs();
        for iz in 0..nodes_z {
            for ix in 0..nodes_x {
                if ix + 1 < nodes_x {
                    graph.add_pair(ix, iz, ix + 1, iz, Axis::EastWest, offset, speed_limit);
                }
                if iz + 1 < nodes_z {
                    graph.add_pair(ix, iz, ix, iz + 1, Axis::NorthSouth, offset, speed_limit);
                }
            }
        }
        graph
    }

    fn add_pair(&mut self, ax: u32, az: u32, bx: u32, bz: u32, axis: Axis, offset: f32, speed: f32) {
        let (a, b) = (self.node_id(ax, az), self.node_id(bx, bz));
        let (pa, pb) = (self.nodes[a as usize], self.nodes[b as usize]);
        for (from, to, start_c, end_c) in [(a, b, pa, pb), (b, a, pb, pa)] {
            let dir = end_c.sub(start_c).normalize_or(Vec2::new(1.0, 0.0));
            let side = dir.right().scale(offset);
            let start = start_c.add(side);
            let end = end_c.add(side);
            self.edges.push(LaneEdge {
                from,
                to,
                start,
                end,
                length: start.distance(end),
                axis,
                speed_limit: speed.max(1.0),
            });
        }
    }

    pub fn outgoing(&self, node: u32) -> impl Iterator<Item = &LaneEdge> {
        self.edges.iter().filter(move |e| e.from == node)
    }

    /// Shortest route as a list of edges (Dijkstra). `None` if
    /// unreachable or either node is out of range.
    pub fn route(&self, from: u32, to: u32) -> Option<Vec<LaneEdge>> {
        let n = self.nodes.len();
        if (from as usize) >= n || (to as usize) >= n {
            return None;
        }
        if from == to {
            return Some(Vec::new());
        }
        let mut dist = vec![f32::INFINITY; n];
        let mut prev: Vec<Option<usize>> = vec![None; n]; // edge index
        let mut done = vec![false; n];
        dist[from as usize] = 0.0;
        loop {
            // O(n^2) selection: fine for city-grid sizes and keeps
            // the crate dependency-free and deterministic.
            let mut current: Option<usize> = None;
            for i in 0..n {
                if !done[i] && dist[i].is_finite() {
                    if current.map_or(true, |c| dist[i] < dist[c]) {
                        current = Some(i);
                    }
                }
            }
            let u = current?;
            if u == to as usize {
                break;
            }
            done[u] = true;
            for (ei, e) in self.edges.iter().enumerate() {
                if e.from as usize == u {
                    let nd = dist[u] + e.length;
                    if nd < dist[e.to as usize] {
                        dist[e.to as usize] = nd;
                        prev[e.to as usize] = Some(ei);
                    }
                }
            }
        }
        if !dist[to as usize].is_finite() {
            return None;
        }
        let mut route = Vec::new();
        let mut at = to as usize;
        while at != from as usize {
            let ei = prev[at]?;
            route.push(self.edges[ei]);
            at = self.edges[ei].from as usize;
        }
        route.reverse();
        Some(route)
    }

    /// Flatten a route into lane-centre waypoints for an agent.
    pub fn route_waypoints(route: &[LaneEdge]) -> Vec<Vec2> {
        let mut pts = Vec::with_capacity(route.len() + 1);
        if let Some(first) = route.first() {
            pts.push(first.start);
            for e in route {
                pts.push(e.end);
            }
        }
        pts
    }
}
