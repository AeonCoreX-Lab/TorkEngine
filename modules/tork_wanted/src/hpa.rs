//! HPA*-style abstract graph over a walkable grid.
//!
//! The grid is divided into square clusters. Each cluster with at
//! least one walkable cell becomes an abstract node at the centroid
//! of its walkable cells; two adjacent clusters are linked when
//! their shared border has at least one walkable crossing, with
//! edge cost = centroid distance. Long-range path cost is then a
//! Dijkstra query over this small graph instead of the full grid.
//! This is the abstract level only — refining an abstract path
//! into cell-by-cell movement is the caller's local pathfinder.

#[derive(Clone, Debug, Default)]
pub struct AbstractGraph {
    pub nodes: Vec<[f32; 2]>,
    edges: Vec<Vec<(usize, f32)>>,
}

impl AbstractGraph {
    pub fn new() -> AbstractGraph {
        AbstractGraph::default()
    }

    pub fn add_node(&mut self, pos: [f32; 2]) -> usize {
        self.nodes.push(pos);
        self.edges.push(Vec::new());
        self.nodes.len() - 1
    }

    /// Undirected edge with a traversal cost.
    pub fn add_edge(&mut self, a: usize, b: usize, cost: f32) {
        if a >= self.nodes.len() || b >= self.nodes.len() || a == b {
            return;
        }
        self.edges[a].push((b, cost));
        self.edges[b].push((a, cost));
    }

    /// Cheapest abstract path cost between two nodes (Dijkstra),
    /// or `None` if unreachable.
    pub fn shortest_cost(&self, from: usize, to: usize) -> Option<f32> {
        let n = self.nodes.len();
        if from >= n || to >= n {
            return None;
        }
        let mut dist = vec![f32::INFINITY; n];
        let mut done = vec![false; n];
        dist[from] = 0.0;
        loop {
            // Pick the unfinished node with smallest distance.
            let mut u: Option<usize> = None;
            let mut best = f32::INFINITY;
            for i in 0..n {
                if !done[i] && dist[i] < best {
                    best = dist[i];
                    u = Some(i);
                }
            }
            let u = u?;
            if u == to {
                return Some(dist[to]);
            }
            done[u] = true;
            for &(v, cost) in &self.edges[u] {
                let nd = dist[u] + cost;
                if nd < dist[v] {
                    dist[v] = nd;
                }
            }
        }
    }
}

/// Abstract graph built from a walkable grid, plus the mapping
/// from grid cells to abstract nodes.
#[derive(Clone, Debug)]
pub struct ClusterGraph {
    pub graph: AbstractGraph,
    pub cluster_cols: usize,
    pub cluster_rows: usize,
    pub cluster_size: usize,
    node_of_cluster: Vec<Option<usize>>,
}

impl ClusterGraph {
    /// Abstract node for the cluster containing grid cell (x, y),
    /// if that cluster has any walkable cell.
    pub fn node_for_cell(&self, x: usize, y: usize) -> Option<usize> {
        let cx = x / self.cluster_size.max(1);
        let cy = y / self.cluster_size.max(1);
        if cx >= self.cluster_cols || cy >= self.cluster_rows {
            return None;
        }
        self.node_of_cluster[cy * self.cluster_cols + cx]
    }

    /// Abstract path cost between two grid cells.
    pub fn cost_between_cells(&self, a: (usize, usize), b: (usize, usize)) -> Option<f32> {
        let na = self.node_for_cell(a.0, a.1)?;
        let nb = self.node_for_cell(b.0, b.1)?;
        self.graph.shortest_cost(na, nb)
    }
}

/// Build the abstract graph for a row-major walkable grid
/// (`walkable[y * width + x]`), clusters of `cluster_size` cells.
pub fn build_cluster_graph(
    walkable: &[bool],
    width: usize,
    height: usize,
    cluster_size: usize,
) -> ClusterGraph {
    let cs = cluster_size.max(1);
    let cols = width.div_ceil(cs);
    let rows = height.div_ceil(cs);
    let at = |x: usize, y: usize| -> bool {
        x < width && y < height && walkable.get(y * width + x).copied().unwrap_or(false)
    };
    let mut graph = AbstractGraph::new();
    let mut node_of_cluster: Vec<Option<usize>> = vec![None; cols * rows];
    for cy in 0..rows {
        for cx in 0..cols {
            let mut sum = [0.0_f32; 2];
            let mut count = 0_u32;
            for y in cy * cs..((cy + 1) * cs).min(height) {
                for x in cx * cs..((cx + 1) * cs).min(width) {
                    if at(x, y) {
                        sum[0] += x as f32;
                        sum[1] += y as f32;
                        count += 1;
                    }
                }
            }
            if count > 0 {
                let centroid = [sum[0] / count as f32, sum[1] / count as f32];
                node_of_cluster[cy * cols + cx] = Some(graph.add_node(centroid));
            }
        }
    }
    // Link adjacent clusters whose shared border has a crossing.
    let link = |graph: &mut AbstractGraph, a: Option<usize>, b: Option<usize>| {
        if let (Some(a), Some(b)) = (a, b) {
            let pa = graph.nodes[a];
            let pb = graph.nodes[b];
            let d = ((pa[0] - pb[0]).powi(2) + (pa[1] - pb[1]).powi(2)).sqrt();
            graph.add_edge(a, b, d.max(1.0));
        }
    };
    for cy in 0..rows {
        for cx in 0..cols {
            let here = node_of_cluster[cy * cols + cx];
            if cx + 1 < cols {
                // Vertical border between column cx and cx+1.
                let bx = (cx + 1) * cs;
                let crossing = (cy * cs..((cy + 1) * cs).min(height))
                    .any(|y| bx > 0 && at(bx - 1, y) && at(bx, y));
                if crossing {
                    link(&mut graph, here, node_of_cluster[cy * cols + cx + 1]);
                }
            }
            if cy + 1 < rows {
                let by = (cy + 1) * cs;
                let crossing = (cx * cs..((cx + 1) * cs).min(width))
                    .any(|x| by > 0 && at(x, by - 1) && at(x, by));
                if crossing {
                    link(&mut graph, here, node_of_cluster[(cy + 1) * cols + cx]);
                }
            }
        }
    }
    ClusterGraph {
        graph,
        cluster_cols: cols,
        cluster_rows: rows,
        cluster_size: cs,
        node_of_cluster,
    }
}
