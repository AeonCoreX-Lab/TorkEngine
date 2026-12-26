//! Node graph: a DAG of typed nodes, evaluated in topological order.
//! Deterministic — node ids are insertion-ordered, ties in the
//! topological sort break by id, and every node's randomness comes
//! from its own seed, so the same graph always yields the same output.

use crate::nodes::{evaluate_node, NodeKind};
use crate::types::Value;
use std::collections::BTreeMap;

pub type NodeId = usize;

#[derive(Clone, Debug, PartialEq)]
pub enum PcgError {
    /// The graph contains a directed cycle; lists nodes stuck in it.
    Cycle { nodes: Vec<NodeId> },
    UnknownNode(NodeId),
    MissingInput { node: NodeId, needed: usize, got: usize },
    TooManyInputs { node: NodeId, max: usize, got: usize },
    TypeMismatch { node: NodeId, expected: &'static str, got: &'static str },
    InvalidParameter { node: NodeId, what: &'static str },
}

impl std::fmt::Display for PcgError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cycle { nodes } => write!(f, "graph contains a cycle involving nodes {nodes:?}"),
            Self::UnknownNode(id) => write!(f, "unknown node {id}"),
            Self::MissingInput { node, needed, got } => {
                write!(f, "node {node} needs {needed} inputs, got {got}")
            }
            Self::TooManyInputs { node, max, got } => {
                write!(f, "node {node} takes at most {max} inputs, got {got}")
            }
            Self::TypeMismatch { node, expected, got } => {
                write!(f, "node {node} expected {expected} input, got {got}")
            }
            Self::InvalidParameter { node, what } => {
                write!(f, "node {node} invalid parameter: {what}")
            }
        }
    }
}
impl std::error::Error for PcgError {}

#[derive(Clone, Debug, Default)]
pub struct Graph {
    nodes: Vec<NodeKind>,
    /// inputs[node] = upstream node ids, in connection order.
    inputs: Vec<Vec<NodeId>>,
}

impl Graph {
    pub fn new() -> Self { Self::default() }

    pub fn add_node(&mut self, kind: NodeKind) -> NodeId {
        self.nodes.push(kind);
        self.inputs.push(Vec::new());
        self.nodes.len() - 1
    }

    /// Connect `from`'s output into `to`'s next input slot. Cycles
    /// are allowed to be *built* (editor UX) and rejected at
    /// evaluation time.
    pub fn connect(&mut self, from: NodeId, to: NodeId) -> Result<(), PcgError> {
        if from >= self.nodes.len() { return Err(PcgError::UnknownNode(from)); }
        if to >= self.nodes.len() { return Err(PcgError::UnknownNode(to)); }
        self.inputs[to].push(from);
        Ok(())
    }

    pub fn node_count(&self) -> usize { self.nodes.len() }
    pub fn kind(&self, id: NodeId) -> Option<&NodeKind> { self.nodes.get(id) }
    pub fn inputs_of(&self, id: NodeId) -> Option<&[NodeId]> {
        self.inputs.get(id).map(|v| v.as_slice())
    }

    /// Topological order (Kahn's algorithm, smallest ready id first
    /// for determinism). Err(Cycle) when some nodes never free up.
    pub fn topological_order(&self) -> Result<Vec<NodeId>, PcgError> {
        let n = self.nodes.len();
        let mut indegree = vec![0usize; n];
        let mut dependents: Vec<Vec<NodeId>> = vec![Vec::new(); n];
        for (node, ups) in self.inputs.iter().enumerate() {
            // Duplicate edges count once for ordering purposes.
            let mut seen: Vec<NodeId> = Vec::new();
            for &up in ups {
                if seen.contains(&up) { continue; }
                seen.push(up);
                indegree[node] += 1;
                dependents[up].push(node);
            }
        }
        let mut ready: Vec<NodeId> = (0..n).filter(|&i| indegree[i] == 0).collect();
        let mut order = Vec::with_capacity(n);
        while let Some(pos) = ready.iter().enumerate().min_by_key(|(_, &id)| id).map(|(p, _)| p) {
            let node = ready.remove(pos);
            order.push(node);
            for &dep in &dependents[node] {
                indegree[dep] -= 1;
                if indegree[dep] == 0 { ready.push(dep); }
            }
        }
        if order.len() != n {
            let stuck: Vec<NodeId> = (0..n).filter(|&i| indegree[i] > 0).collect();
            return Err(PcgError::Cycle { nodes: stuck });
        }
        Ok(order)
    }

    /// Evaluate every node, returning all outputs keyed by node id.
    pub fn evaluate(&self) -> Result<BTreeMap<NodeId, Value>, PcgError> {
        let order = self.topological_order()?;
        let mut outputs: BTreeMap<NodeId, Value> = BTreeMap::new();
        for node in order {
            let inputs: Vec<&Value> = self.inputs[node]
                .iter()
                .map(|up| outputs.get(up).expect("topological order"))
                .collect();
            let value = evaluate_node(node, &self.nodes[node], &inputs)?;
            outputs.insert(node, value);
        }
        Ok(outputs)
    }

    /// Evaluate and return one node's output.
    pub fn evaluate_output(&self, node: NodeId) -> Result<Value, PcgError> {
        if node >= self.nodes.len() { return Err(PcgError::UnknownNode(node)); }
        let mut outputs = self.evaluate()?;
        Ok(outputs.remove(&node).expect("evaluated"))
    }
}
