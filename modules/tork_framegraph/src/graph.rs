//! Graph compilation: validation, dependency scheduling, dead-pass
//! culling, barrier derivation and alias planning.
//!
//! The model follows the idea shared by modern data-driven renderers:
//! passes declare only what they read and write; ordering, resource
//! lifetimes and synchronisation are derived, never hand-written.

use std::collections::HashMap;

use crate::alias::{plan_aliasing, AliasPlan, LiveInterval};
use crate::pass::PassDesc;
use crate::resource::{Access, Lifetime, ResourceDesc};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GraphError {
    DuplicateResource(String),
    DuplicatePass(String),
    UnknownResource { pass: String, resource: String },
    /// A pass reads a transient resource nobody writes.
    UnwrittenRead { pass: String, resource: String },
    /// Dependency cycle; carries the passes stuck in it.
    Cycle(Vec<String>),
}

impl std::fmt::Display for GraphError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GraphError::DuplicateResource(n) => write!(f, "duplicate resource '{n}'"),
            GraphError::DuplicatePass(n) => write!(f, "duplicate pass '{n}'"),
            GraphError::UnknownResource { pass, resource } => {
                write!(f, "pass '{pass}' touches undeclared resource '{resource}'")
            }
            GraphError::UnwrittenRead { pass, resource } => {
                write!(f, "pass '{pass}' reads transient '{resource}' that no pass writes")
            }
            GraphError::Cycle(passes) => write!(f, "dependency cycle among {passes:?}"),
        }
    }
}
impl std::error::Error for GraphError {}

/// One synchronisation point the backend must emit before a pass:
/// the resource changes from `from` access to `to` access.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Barrier {
    pub before_pass: String,
    pub resource: String,
    pub from: Access,
    pub to: Access,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledGraph {
    /// Pass names in execution order (culled passes removed).
    pub order: Vec<String>,
    /// Enabled passes removed because nothing live consumes them.
    pub culled: Vec<String>,
    pub barriers: Vec<Barrier>,
    pub aliasing: AliasPlan,
}

#[derive(Debug, Default)]
pub struct FrameGraph {
    resources: Vec<ResourceDesc>,
    passes: Vec<PassDesc>,
}

impl FrameGraph {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_resource(&mut self, resource: ResourceDesc) -> &mut Self {
        self.resources.push(resource);
        self
    }

    pub fn add_pass(&mut self, pass: PassDesc) -> &mut Self {
        self.passes.push(pass);
        self
    }

    pub fn compile(&self) -> Result<CompiledGraph, GraphError> {
        // ---- validate names and references ----
        let mut resource_index: HashMap<&str, usize> = HashMap::new();
        for (i, r) in self.resources.iter().enumerate() {
            if resource_index.insert(r.name.as_str(), i).is_some() {
                return Err(GraphError::DuplicateResource(r.name.clone()));
            }
        }
        let mut seen_passes = std::collections::HashSet::new();
        for p in &self.passes {
            if !seen_passes.insert(p.name.as_str()) {
                return Err(GraphError::DuplicatePass(p.name.clone()));
            }
            for (name, _) in &p.accesses {
                if !resource_index.contains_key(name.as_str()) {
                    return Err(GraphError::UnknownResource {
                        pass: p.name.clone(),
                        resource: name.clone(),
                    });
                }
            }
        }

        let enabled: Vec<usize> = self
            .passes
            .iter()
            .enumerate()
            .filter(|(_, p)| p.enabled)
            .map(|(i, _)| i)
            .collect();

        // A transient read with no writer anywhere is a authoring bug,
        // not something to silently schedule around.
        let written: std::collections::HashSet<&str> = enabled
            .iter()
            .flat_map(|&i| self.passes[i].accesses.iter())
            .filter(|(_, a)| a.writes())
            .map(|(n, _)| n.as_str())
            .collect();
        for &i in &enabled {
            for (name, access) in &self.passes[i].accesses {
                let r = &self.resources[resource_index[name.as_str()]];
                if access.reads()
                    && r.lifetime == Lifetime::Transient
                    && !written.contains(name.as_str())
                {
                    return Err(GraphError::UnwrittenRead {
                        pass: self.passes[i].name.clone(),
                        resource: name.clone(),
                    });
                }
            }
        }

        // ---- culling: keep passes feeding imported/history writes,
        // side effects, or (transitively) a kept pass's reads ----
        let mut live_resource = vec![false; self.resources.len()];
        for (i, r) in self.resources.iter().enumerate() {
            if r.lifetime != Lifetime::Transient {
                live_resource[i] = true;
            }
        }
        let mut keep = vec![false; self.passes.len()];
        loop {
            let mut changed = false;
            for &i in &enabled {
                if keep[i] {
                    continue;
                }
                let p = &self.passes[i];
                let feeds_live = p.accesses.iter().any(|(n, a)| {
                    a.writes() && live_resource[resource_index[n.as_str()]]
                });
                if p.side_effect || feeds_live {
                    keep[i] = true;
                    changed = true;
                    for (n, a) in &p.accesses {
                        if a.reads() {
                            live_resource[resource_index[n.as_str()]] = true;
                        }
                    }
                }
            }
            if !changed {
                break;
            }
        }
        let kept: Vec<usize> = enabled.iter().copied().filter(|&i| keep[i]).collect();
        let culled: Vec<String> = enabled
            .iter()
            .filter(|&&i| !keep[i])
            .map(|&i| self.passes[i].name.clone())
            .collect();

        // ---- dependency edges between kept passes ----
        // RAW: reader after writer. WAW: later writer after earlier.
        // WAR: writer after readers of the previous contents.
        // Declaration order breaks same-resource ordering, matching how
        // authors list a pipeline top to bottom.
        let mut edges: Vec<Vec<usize>> = vec![Vec::new(); self.passes.len()];
        let mut indegree = vec![0usize; self.passes.len()];
        let add_edge = |from: usize, to: usize, edges: &mut Vec<Vec<usize>>, indegree: &mut Vec<usize>| {
            if from != to && !edges[from].contains(&to) {
                edges[from].push(to);
                indegree[to] += 1;
            }
        };
        for &i in &kept {
            for &j in &kept {
                if j <= i {
                    continue;
                }
                for (n, a) in &self.passes[i].accesses {
                    for (m, b) in &self.passes[j].accesses {
                        if n == m && (a.writes() || b.writes()) {
                            add_edge(i, j, &mut edges, &mut indegree);
                        }
                    }
                }
            }
        }

        // ---- schedule: Kahn, priority then declaration order ----
        let mut ready: Vec<usize> = kept.iter().copied().filter(|&i| indegree[i] == 0).collect();
        let mut order_idx: Vec<usize> = Vec::new();
        while !ready.is_empty() {
            ready.sort_by_key(|&i| (self.passes[i].priority, i));
            let next = ready.remove(0);
            order_idx.push(next);
            for &to in &edges[next] {
                indegree[to] -= 1;
                if indegree[to] == 0 {
                    ready.push(to);
                }
            }
        }
        if order_idx.len() != kept.len() {
            let stuck: Vec<String> = kept
                .iter()
                .filter(|&&i| indegree[i] > 0)
                .map(|&i| self.passes[i].name.clone())
                .collect();
            return Err(GraphError::Cycle(stuck));
        }

        // ---- barriers + live intervals from the schedule ----
        let mut barriers = Vec::new();
        let mut last_access: HashMap<&str, Access> = HashMap::new();
        let mut intervals: Vec<Option<LiveInterval>> = vec![None; self.resources.len()];
        for (step, &i) in order_idx.iter().enumerate() {
            for (name, access) in &self.passes[i].accesses {
                if let Some(&prev) = last_access.get(name.as_str()) {
                    if prev.writes() || access.writes() {
                        barriers.push(Barrier {
                            before_pass: self.passes[i].name.clone(),
                            resource: name.clone(),
                            from: prev,
                            to: *access,
                        });
                    }
                }
                last_access.insert(name.as_str(), *access);
                let ri = resource_index[name.as_str()];
                match &mut intervals[ri] {
                    None => intervals[ri] = Some(LiveInterval { first: step, last: step }),
                    Some(iv) => iv.last = step,
                }
            }
        }

        Ok(CompiledGraph {
            order: order_idx.iter().map(|&i| self.passes[i].name.clone()).collect(),
            culled,
            barriers,
            aliasing: plan_aliasing(&self.resources, &intervals),
        })
    }
}
