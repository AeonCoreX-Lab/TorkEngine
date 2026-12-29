//! Explicit task DAG for one frame: ECS / render / audio work
//! declared as a single dependency graph over [`Scheduler`].
//!
//! [`TaskGraph`](crate::TaskGraph) is the low-level primitive
//! (anonymous nodes, edges, submit). This module is the frame-level
//! layer games declare work in:
//!
//! * **Named nodes in priority pools.** Every node belongs to a
//!   [`Pool`] (ECS, render, audio, general, custom) with a base
//!   priority and optional pin affinity; the node's effective
//!   priority is `max(node, pool base)`. Pools are scheduling
//!   domains over the one scheduler, not separate thread pools, so
//!   cross-domain parallelism is ordered and profiled as one graph.
//! * **Explicit + derived edges.** `depends_on` edges are declared
//!   directly; `reads`/`writes` resource declarations derive
//!   conflict edges in declaration order (write→read, write→write,
//!   read→write on the same [`ResourceId`]), so two systems that
//!   touch the same buffer cannot race even if the author forgot
//!   an edge.
//! * **Validation before anything runs.** Duplicate/empty names,
//!   self-dependencies, unknown nodes/pools and cycles (reported
//!   as the actual cycle path, by name) are rejected by
//!   [`FrameGraph::validate`]; `submit` validates first and runs
//!   nothing on error.
//! * **Deterministic plan.** [`GraphPlan`] is a pure function of
//!   the declared graph: ready nodes are ordered by effective
//!   priority, then longest cost-to-sink, then name — never by
//!   insertion order or hash iteration. The same graph declared in
//!   a different order produces the identical plan (tested).
//!   Execution on the pool is still parallel, so completion order
//!   of independent nodes is unspecified; the plan is the
//!   scheduling intent and the profiling view (levels = parallel
//!   waves, critical path = frame lower bound at declared costs).
//! * **Deterministic inline execution.** [`FrameGraph::run_inline`]
//!   executes nodes sequentially in plan order on the calling
//!   thread — for deterministic simulation, replay, and tests
//!   that must not depend on thread timing.
//!
//! Honest limits: declared costs are estimates supplied by the
//! caller; the critical path is only as honest as those numbers.
//! Resource ids are caller-assigned integers — the graph cannot
//! verify a node really touches what it declares. A panicked node
//! still releases its dependents on the scheduler path (reported
//! via the handle); inline execution records panics and continues
//! with the remaining plan.

use crate::graph::{GraphError, GraphHandle, NodeId, TaskGraph};
use crate::priority::{Pin, Pool, PoolConfig, Priority};
use crate::queue::Job;
use crate::scheduler::Scheduler;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Caller-assigned identity of a shared resource (a component
/// column, a GPU buffer, an audio bus, ...). Only equality matters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ResourceId(pub u32);

impl ResourceId {
    pub const fn new(id: u32) -> Self {
        ResourceId(id)
    }
}

/// How a node accesses a resource.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
}

impl Access {
    fn conflicts(self, other: Access) -> bool {
        // Read/read never conflicts; anything involving a write does.
        self == Access::Write || other == Access::Write
    }
}

/// Node identity inside a [`FrameGraph`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DagNodeId(pub usize);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DagError {
    /// Two nodes share a name; names are the plan's identity.
    DuplicateName(String),
    /// A node was declared with an empty name.
    EmptyName(DagNodeId),
    /// An edge or access referenced a node that does not exist.
    UnknownNode(DagNodeId),
    /// A node was declared to depend on itself.
    SelfDependency(String),
    /// `Pool::Custom(i)` with no config registered for `i`.
    UnknownPool(u16),
    /// Dependency cycle, as the node names along the cycle with
    /// the first name repeated at the end (`a -> b -> a`).
    Cycle(Vec<String>),
}

impl fmt::Display for DagError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DagError::DuplicateName(n) => write!(f, "duplicate task node name '{n}'"),
            DagError::EmptyName(id) => write!(f, "task node {} has an empty name", id.0),
            DagError::UnknownNode(id) => write!(f, "unknown task node {}", id.0),
            DagError::SelfDependency(n) => write!(f, "task node '{n}' depends on itself"),
            DagError::UnknownPool(i) => write!(f, "custom pool {i} has no registered config"),
            DagError::Cycle(path) => write!(f, "task graph cycle: {}", path.join(" -> ")),
        }
    }
}
impl std::error::Error for DagError {}

struct DagNode {
    name: String,
    pool: Pool,
    priority: Priority,
    pin_override: Option<Option<Pin>>,
    cost_us: u64,
    job: Option<Job>,
    accesses: Vec<(ResourceId, Access)>,
}

/// One node of a validated [`GraphPlan`], in scheduling order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanNode {
    pub name: String,
    pub pool: Pool,
    /// `max(node priority, pool base priority)`.
    pub effective_priority: Priority,
    /// Pin the node will run under, if any.
    pub pin: Option<Pin>,
    /// Declared cost estimate in microseconds.
    pub cost_us: u64,
    /// Parallel wave: longest predecessor chain length (0 = root).
    pub level: usize,
    /// Predecessor names, sorted.
    pub predecessors: Vec<String>,
}

/// Per-pool totals in a plan.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PoolStats {
    pub nodes: usize,
    pub cost_us: u64,
}

/// A validated, deterministic scheduling plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphPlan {
    /// Nodes in deterministic scheduling order.
    pub order: Vec<PlanNode>,
    /// Node names grouped by parallel wave (level), each wave in
    /// scheduling order.
    pub levels: Vec<Vec<String>>,
    /// Longest declared-cost path through the graph, by name.
    pub critical_path: Vec<String>,
    /// Sum of declared costs along the critical path: a lower
    /// bound on frame time if costs are honest and parallelism is
    /// unbounded.
    pub critical_path_us: u64,
    /// Widest parallel wave.
    pub max_width: usize,
    /// Totals per pool, keyed by pool (deterministic order).
    pub pools: BTreeMap<Pool, PoolStats>,
}

impl GraphPlan {
    pub fn node_count(&self) -> usize {
        self.order.len()
    }
    /// Node names in scheduling order.
    pub fn names(&self) -> Vec<&str> {
        self.order.iter().map(|n| n.name.as_str()).collect()
    }
    pub fn total_cost_us(&self) -> u64 {
        self.order.iter().map(|n| n.cost_us).sum()
    }
}

/// Result of [`FrameGraph::run_inline`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlineReport {
    pub plan: GraphPlan,
    /// Names of nodes that panicked, in execution order. Every
    /// node still ran.
    pub panicked: Vec<String>,
}

/// Builder for one frame's explicit task DAG. Declare nodes,
/// edges and resource accesses, then [`FrameGraph::validate`],
/// [`FrameGraph::submit`] or [`FrameGraph::run_inline`].
#[derive(Default)]
pub struct FrameGraph {
    nodes: Vec<DagNode>,
    /// Explicit edges as (before, after) index pairs.
    edges: Vec<(usize, usize)>,
    pool_configs: BTreeMap<Pool, PoolConfig>,
}

impl FrameGraph {
    pub fn new() -> Self {
        FrameGraph::default()
    }

    /// Override a pool's base priority / pin affinity. Custom
    /// pools must be registered here before use.
    pub fn set_pool(&mut self, pool: Pool, config: PoolConfig) {
        self.pool_configs.insert(pool, config);
    }

    fn pool_config(&self, pool: Pool) -> Result<PoolConfig, DagError> {
        if let Some(c) = self.pool_configs.get(&pool) {
            return Ok(*c);
        }
        match pool {
            Pool::Custom(i) => Err(DagError::UnknownPool(i)),
            _ => Ok(PoolConfig::new(pool.default_priority())),
        }
    }

    /// Declare a node. `cost_us` is the caller's estimate, used
    /// only for plan ordering and the critical path.
    pub fn add<F>(
        &mut self,
        name: &str,
        pool: Pool,
        priority: Priority,
        cost_us: u64,
        f: F,
    ) -> DagNodeId
    where
        F: FnOnce() + Send + 'static,
    {
        let id = DagNodeId(self.nodes.len());
        self.nodes.push(DagNode {
            name: name.to_string(),
            pool,
            priority,
            pin_override: None,
            cost_us,
            job: Some(Box::new(f)),
            accesses: Vec::new(),
        });
        id
    }

    /// Override the pin for one node (`None` = stealable, ignoring
    /// the pool's pin).
    pub fn pin(&mut self, node: DagNodeId, pin: Option<Pin>) -> Result<(), DagError> {
        let n = self
            .nodes
            .get_mut(node.0)
            .ok_or(DagError::UnknownNode(node))?;
        n.pin_override = Some(pin);
        Ok(())
    }

    /// `after` runs only once `before` has completed.
    pub fn depends_on(&mut self, after: DagNodeId, before: DagNodeId) -> Result<(), DagError> {
        if after.0 >= self.nodes.len() {
            return Err(DagError::UnknownNode(after));
        }
        if before.0 >= self.nodes.len() {
            return Err(DagError::UnknownNode(before));
        }
        if after == before {
            return Err(DagError::SelfDependency(self.nodes[after.0].name.clone()));
        }
        self.edges.push((before.0, after.0));
        Ok(())
    }

    /// Declare resource reads; conflict edges are derived at
    /// validation time in declaration order.
    pub fn reads(&mut self, node: DagNodeId, resources: &[ResourceId]) -> Result<(), DagError> {
        self.access(node, resources, Access::Read)
    }

    /// Declare resource writes; see [`FrameGraph::reads`].
    pub fn writes(&mut self, node: DagNodeId, resources: &[ResourceId]) -> Result<(), DagError> {
        self.access(node, resources, Access::Write)
    }

    fn access(
        &mut self,
        node: DagNodeId,
        resources: &[ResourceId],
        access: Access,
    ) -> Result<(), DagError> {
        let n = self
            .nodes
            .get_mut(node.0)
            .ok_or(DagError::UnknownNode(node))?;
        for &r in resources {
            if !n.accesses.contains(&(r, access)) {
                n.accesses.push((r, access));
            }
        }
        Ok(())
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// All edges (explicit + resource-derived), deduplicated and
    /// sorted. Derived edges follow declaration order: for nodes
    /// `i` declared before `j`, a conflicting access on a shared
    /// resource adds `i -> j`.
    fn all_edges(&self) -> BTreeSet<(usize, usize)> {
        let mut edges: BTreeSet<(usize, usize)> = self.edges.iter().copied().collect();
        for i in 0..self.nodes.len() {
            for j in (i + 1)..self.nodes.len() {
                let conflict = self.nodes[i].accesses.iter().any(|(ri, ai)| {
                    self.nodes[j]
                        .accesses
                        .iter()
                        .any(|(rj, aj)| ri == rj && ai.conflicts(*aj))
                });
                if conflict {
                    edges.insert((i, j));
                }
            }
        }
        edges
    }

    /// Validate the graph and compute its deterministic plan.
    /// Nothing runs; safe to call every frame for profiling.
    pub fn validate(&self) -> Result<GraphPlan, DagError> {
        // Names: non-empty and unique (they are plan identity).
        let mut by_name: BTreeMap<&str, usize> = BTreeMap::new();
        for (i, node) in self.nodes.iter().enumerate() {
            if node.name.is_empty() {
                return Err(DagError::EmptyName(DagNodeId(i)));
            }
            if by_name.insert(node.name.as_str(), i).is_some() {
                return Err(DagError::DuplicateName(node.name.clone()));
            }
            self.pool_config(node.pool)?;
        }

        let edges = self.all_edges();
        let n = self.nodes.len();
        let mut successors: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut predecessors: Vec<Vec<usize>> = vec![Vec::new(); n];
        for &(before, after) in &edges {
            successors[before].push(after);
            predecessors[after].push(before);
        }

        // Cycle detection: iterative DFS in name order so the
        // reported cycle is deterministic.
        if let Some(cycle) = self.find_cycle(&successors, &by_name) {
            return Err(DagError::Cycle(cycle));
        }

        // Longest declared-cost path from each node to a sink
        // (including its own cost), for ready ordering. Computed
        // by memoised DFS; the graph is acyclic here.
        fn to_sink(
            i: usize,
            successors: &[Vec<usize>],
            costs: &[u64],
            memo: &mut [Option<u64>],
        ) -> u64 {
            if let Some(v) = memo[i] {
                return v;
            }
            memo[i] = Some(costs[i]); // guard; acyclic, never read
            let best = successors[i]
                .iter()
                .map(|&s| to_sink(s, successors, costs, memo))
                .max()
                .unwrap_or(0);
            let v = costs[i].saturating_add(best);
            memo[i] = Some(v);
            v
        }
        let costs: Vec<u64> = self.nodes.iter().map(|x| x.cost_us).collect();
        let mut memo: Vec<Option<u64>> = vec![None; n];
        let sink_cost: Vec<u64> = (0..n)
            .map(|i| to_sink(i, &successors, &costs, &mut memo))
            .collect();

        let effective: Vec<Priority> = self
            .nodes
            .iter()
            .map(|node| {
                let base = self.pool_config(node.pool).unwrap().base_priority;
                node.priority.max(base)
            })
            .collect();

        // Kahn with a deterministic ready ordering: effective
        // priority desc, cost-to-sink desc, name asc. Insertion
        // order never participates.
        let mut indegree: Vec<usize> = predecessors.iter().map(|p| p.len()).collect();
        let mut level: Vec<usize> = vec![0; n];
        let mut ready: Vec<usize> = (0..n).filter(|&i| indegree[i] == 0).collect();
        let mut order_idx: Vec<usize> = Vec::with_capacity(n);
        while !ready.is_empty() {
            ready.sort_by(|&a, &b| {
                effective[b]
                    .cmp(&effective[a])
                    .then(sink_cost[b].cmp(&sink_cost[a]))
                    .then(self.nodes[a].name.cmp(&self.nodes[b].name))
            });
            let i = ready.remove(0);
            order_idx.push(i);
            for &s in &successors[i] {
                level[s] = level[s].max(level[i] + 1);
                indegree[s] -= 1;
                if indegree[s] == 0 {
                    ready.push(s);
                }
            }
        }
        debug_assert_eq!(order_idx.len(), n, "cycle check already passed");

        // Critical path: longest cost path ending anywhere, with
        // name tie-breaking for determinism.
        let mut dist: Vec<u64> = vec![0; n];
        let mut parent: Vec<Option<usize>> = vec![None; n];
        for &i in &order_idx {
            let mut best: Option<(u64, usize)> = None;
            for &p in &predecessors[i] {
                let cand = dist[p];
                let better = match best {
                    None => true,
                    Some((bd, bp)) => {
                        cand > bd || (cand == bd && self.nodes[p].name < self.nodes[bp].name)
                    }
                };
                if better {
                    best = Some((cand, p));
                }
            }
            dist[i] = costs[i].saturating_add(best.map(|(d, _)| d).unwrap_or(0));
            parent[i] = best.map(|(_, p)| p);
        }
        let (critical_path, critical_path_us) = if n == 0 {
            (Vec::new(), 0)
        } else {
            let end = (0..n)
                .max_by(|&a, &b| {
                    dist[a]
                        .cmp(&dist[b])
                        .then(self.nodes[b].name.cmp(&self.nodes[a].name))
                })
                .unwrap();
            let mut path = Vec::new();
            let mut cur = Some(end);
            while let Some(i) = cur {
                path.push(self.nodes[i].name.clone());
                cur = parent[i];
            }
            path.reverse();
            (path, dist[end])
        };

        let mut pools: BTreeMap<Pool, PoolStats> = BTreeMap::new();
        for node in &self.nodes {
            let s = pools.entry(node.pool).or_default();
            s.nodes += 1;
            s.cost_us = s.cost_us.saturating_add(node.cost_us);
        }

        let order: Vec<PlanNode> = order_idx
            .iter()
            .map(|&i| {
                let node = &self.nodes[i];
                let config = self.pool_config(node.pool).unwrap();
                let mut preds: Vec<String> = predecessors[i]
                    .iter()
                    .map(|&p| self.nodes[p].name.clone())
                    .collect();
                preds.sort();
                PlanNode {
                    name: node.name.clone(),
                    pool: node.pool,
                    effective_priority: effective[i],
                    pin: node.pin_override.unwrap_or(config.pin),
                    cost_us: node.cost_us,
                    level: level[i],
                    predecessors: preds,
                }
            })
            .collect();

        let wave_count = order.iter().map(|p| p.level + 1).max().unwrap_or(0);
        let mut levels: Vec<Vec<String>> = vec![Vec::new(); wave_count];
        for p in &order {
            levels[p.level].push(p.name.clone());
        }
        let max_width = levels.iter().map(|l| l.len()).max().unwrap_or(0);

        Ok(GraphPlan {
            order,
            levels,
            critical_path,
            critical_path_us,
            max_width,
            pools,
        })
    }

    fn find_cycle(
        &self,
        successors: &[Vec<usize>],
        by_name: &BTreeMap<&str, usize>,
    ) -> Option<Vec<String>> {
        #[derive(Clone, Copy, PartialEq)]
        enum Mark {
            White,
            Grey,
            Black,
        }
        let mut marks = vec![Mark::White; self.nodes.len()];
        // Visit roots and successors in name order.
        let sorted_succ: Vec<Vec<usize>> = successors
            .iter()
            .map(|succ| {
                let mut s = succ.clone();
                s.sort_by(|&a, &b| self.nodes[a].name.cmp(&self.nodes[b].name));
                s
            })
            .collect();
        for &root in by_name.values() {
            if marks[root] != Mark::White {
                continue;
            }
            // Stack of (node, next successor index); path = grey chain.
            let mut stack: Vec<(usize, usize)> = vec![(root, 0)];
            let mut path: Vec<usize> = vec![root];
            marks[root] = Mark::Grey;
            while let Some(&(node, next)) = stack.last() {
                if next < sorted_succ[node].len() {
                    let succ = sorted_succ[node][next];
                    stack.last_mut().unwrap().1 += 1;
                    match marks[succ] {
                        Mark::Grey => {
                            let start = path.iter().position(|&p| p == succ).unwrap();
                            let mut cycle: Vec<String> = path[start..]
                                .iter()
                                .map(|&p| self.nodes[p].name.clone())
                                .collect();
                            cycle.push(self.nodes[succ].name.clone());
                            return Some(cycle);
                        }
                        Mark::White => {
                            marks[succ] = Mark::Grey;
                            stack.push((succ, 0));
                            path.push(succ);
                        }
                        Mark::Black => {}
                    }
                } else {
                    marks[node] = Mark::Black;
                    stack.pop();
                    path.pop();
                }
            }
        }
        None
    }

    /// Validate, then submit to the scheduler. Returns the handle
    /// and the plan that was submitted. On validation error
    /// nothing runs.
    pub fn submit(mut self, scheduler: &Scheduler) -> Result<(GraphHandle, GraphPlan), DagError> {
        let plan = self.validate()?;
        let edges = self.all_edges();
        let mut graph = TaskGraph::new();
        let mut ids: Vec<NodeId> = Vec::with_capacity(self.nodes.len());
        let configs: Vec<PoolConfig> = self
            .nodes
            .iter()
            .map(|n| self.pool_config(n.pool).unwrap())
            .collect();
        for (node, config) in self.nodes.iter_mut().zip(configs.iter()) {
            let effective = node.priority.max(config.base_priority);
            let pin = node.pin_override.unwrap_or(config.pin);
            let job = node.job.take().expect("node job present");
            let id = match pin {
                Some(pin) => graph.add_pinned(pin, effective, job),
                None => graph.add(effective, job),
            };
            ids.push(id);
        }
        for (before, after) in edges {
            graph
                .depends_on(ids[after], ids[before])
                .map_err(|e| match e {
                    GraphError::UnknownNode(id) => DagError::UnknownNode(DagNodeId(id.0)),
                    GraphError::Cycle => DagError::Cycle(Vec::new()),
                })?;
        }
        let handle = graph.submit(scheduler).map_err(|e| match e {
            GraphError::UnknownNode(id) => DagError::UnknownNode(DagNodeId(id.0)),
            // validate() already proved acyclicity; unreachable in
            // practice, reported honestly if it ever happens.
            GraphError::Cycle => DagError::Cycle(Vec::new()),
        })?;
        Ok((handle, plan))
    }

    /// Execute sequentially in plan order on the calling thread.
    /// Deterministic regardless of worker count — the mode for
    /// simulation replay and timing-independent tests. Panics are
    /// caught per node, recorded, and execution continues.
    pub fn run_inline(mut self) -> Result<InlineReport, DagError> {
        let plan = self.validate()?;
        let index_of: BTreeMap<String, usize> = self
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.name.clone(), i))
            .collect();
        let mut panicked = Vec::new();
        for plan_node in &plan.order {
            let i = index_of[plan_node.name.as_str()];
            let job = self.nodes[i].job.take().expect("node job present");
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)).is_err() {
                panicked.push(plan_node.name.clone());
            }
        }
        Ok(InlineReport { plan, panicked })
    }
}
