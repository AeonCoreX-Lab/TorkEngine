//! Task graphs: nodes with explicit dependencies.
//!
//! Build a graph, add edges `before -> after`, then submit it whole.
//! A node becomes runnable when all its predecessors complete; nodes
//! with no predecessors are enqueued immediately. Cycles are
//! detected at submit time and nothing runs if one exists. A
//! panicked node still releases its dependents (the panic is
//! reported in the graph result), so a graph can never wedge.

use crate::completion::Completion;
use crate::handle::TaskPanicked;
use crate::priority::{Pin, Priority};
use crate::queue::Job;
use crate::scheduler::Scheduler;
use std::fmt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NodeId(pub usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphError {
    /// The dependency edges contain a cycle; nothing was submitted.
    Cycle,
    /// An edge referenced a node that does not exist.
    UnknownNode(NodeId),
}

impl fmt::Display for GraphError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GraphError::Cycle => write!(f, "task graph contains a cycle"),
            GraphError::UnknownNode(id) => write!(f, "unknown graph node {}", id.0),
        }
    }
}
impl std::error::Error for GraphError {}

struct Node {
    priority: Priority,
    pin: Option<Pin>,
    job: Option<Job>,
    dependents: Vec<usize>,
    indegree: usize,
}

#[derive(Default)]
pub struct TaskGraph {
    nodes: Vec<Node>,
}

impl TaskGraph {
    pub fn new() -> Self {
        TaskGraph { nodes: Vec::new() }
    }

    pub fn add<F>(&mut self, priority: Priority, f: F) -> NodeId
    where
        F: FnOnce() + Send + 'static,
    {
        let id = NodeId(self.nodes.len());
        self.nodes.push(Node {
            priority,
            pin: None,
            job: Some(Box::new(f)),
            dependents: Vec::new(),
            indegree: 0,
        });
        id
    }

    /// Like [`TaskGraph::add`], but the node only runs on the
    /// pinned thread (never stolen). `Pin::Main` nodes run when
    /// the main thread pumps or helps in `wait`.
    pub fn add_pinned<F>(&mut self, pin: Pin, priority: Priority, f: F) -> NodeId
    where
        F: FnOnce() + Send + 'static,
    {
        let id = self.add(priority, f);
        self.nodes[id.0].pin = Some(pin);
        id
    }

    /// `after` runs only once `before` has completed.
    pub fn depends_on(&mut self, after: NodeId, before: NodeId) -> Result<(), GraphError> {
        if after.0 >= self.nodes.len() {
            return Err(GraphError::UnknownNode(after));
        }
        if before.0 >= self.nodes.len() {
            return Err(GraphError::UnknownNode(before));
        }
        if !self.nodes[before.0].dependents.contains(&after.0) {
            self.nodes[before.0].dependents.push(after.0);
            self.nodes[after.0].indegree += 1;
        }
        Ok(())
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// Validate (cycle check via Kahn's algorithm) and submit.
    pub fn submit(self, scheduler: &Scheduler) -> Result<GraphHandle, GraphError> {
        // Cycle check on a scratch copy of indegrees.
        let mut indegree: Vec<usize> = self.nodes.iter().map(|n| n.indegree).collect();
        let mut stack: Vec<usize> = (0..self.nodes.len())
            .filter(|&i| indegree[i] == 0)
            .collect();
        let mut visited = 0;
        while let Some(i) = stack.pop() {
            visited += 1;
            for &d in &self.nodes[i].dependents {
                indegree[d] -= 1;
                if indegree[d] == 0 {
                    stack.push(d);
                }
            }
        }
        if visited != self.nodes.len() {
            return Err(GraphError::Cycle);
        }

        let total = self.nodes.len();
        let completion = Arc::new(Completion::new());
        let handle = GraphHandle {
            completion: completion.clone(),
            scheduler: scheduler.clone(),
            node_count: total,
        };
        if total == 0 {
            completion.complete(false);
            return Ok(handle);
        }

        struct Runtime {
            priority: Priority,
            pin: Option<Pin>,
            job: Mutex<Option<Job>>,
            dependents: Vec<usize>,
            remaining: AtomicUsize,
        }
        struct Shared {
            nodes: Vec<Runtime>,
            unfinished: AtomicUsize,
            panicked: AtomicUsize,
            completion: Arc<Completion>,
            scheduler: Scheduler,
        }
        fn launch(shared: &Arc<Shared>, index: usize) {
            let node = &shared.nodes[index];
            let job = node.job.lock().unwrap().take().expect("node job present");
            // Dependents release from the completion callback, which
            // the scheduler wrapper runs after counting the task
            // complete (and after catching any panic).
            let cell = Arc::new(Completion::new());
            let shared2 = shared.clone();
            let cell2 = cell.clone();
            cell.on_complete(Box::new(move || {
                if cell2.panicked() {
                    shared2.panicked.fetch_add(1, Ordering::Relaxed);
                }
                for &dep in &shared2.nodes[index].dependents {
                    if shared2.nodes[dep].remaining.fetch_sub(1, Ordering::AcqRel) == 1 {
                        launch(&shared2, dep);
                    }
                }
                if shared2.unfinished.fetch_sub(1, Ordering::AcqRel) == 1 {
                    let any_panic = shared2.panicked.load(Ordering::Relaxed) > 0;
                    shared2.completion.complete(any_panic);
                }
            }));
            shared
                .scheduler
                .enqueue_wrapped(node.priority, node.pin, job, cell);
        }

        let shared = Arc::new(Shared {
            nodes: self
                .nodes
                .into_iter()
                .map(|n| Runtime {
                    priority: n.priority,
                    pin: n.pin,
                    job: Mutex::new(n.job),
                    dependents: n.dependents,
                    remaining: AtomicUsize::new(n.indegree),
                })
                .collect(),
            unfinished: AtomicUsize::new(total),
            panicked: AtomicUsize::new(0),
            completion,
            scheduler: scheduler.clone(),
        });
        // Collect roots before launching any: a fast root could
        // otherwise release a dependent that this loop then launches
        // a second time.
        let roots: Vec<usize> = (0..total)
            .filter(|&i| shared.nodes[i].remaining.load(Ordering::Relaxed) == 0)
            .collect();
        for i in roots {
            launch(&shared, i);
        }
        Ok(handle)
    }
}

/// Handle to a submitted graph.
#[derive(Clone)]
pub struct GraphHandle {
    completion: Arc<Completion>,
    scheduler: Scheduler,
    node_count: usize,
}

impl GraphHandle {
    pub fn is_done(&self) -> bool {
        self.completion.is_done()
    }
    pub fn node_count(&self) -> usize {
        self.node_count
    }
    /// Wait (helping) for every node. `Err(TaskPanicked)` if any
    /// node panicked; all nodes still ran.
    pub fn wait(&self) -> Result<(), TaskPanicked> {
        while !self.completion.is_done() {
            if !self.scheduler.help_once() {
                std::thread::park_timeout(std::time::Duration::from_micros(200));
            }
        }
        if self.completion.panicked() {
            Err(TaskPanicked)
        } else {
            Ok(())
        }
    }
}
