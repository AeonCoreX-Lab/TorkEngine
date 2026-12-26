//! The frame graph: declare resources and passes, compile to a
//! schedule with automatic barriers, lifetimes and a prewarm plan.
//!
//! Dependency model (single queue, like one Godot RenderingDevice
//! compute list): passes keep insertion order unless explicit
//! `depends_on` edges force a reorder. Resource hazards between
//! consecutive accesses — read-after-write, write-after-write and
//! write-after-read — become barrier steps in the schedule
//! (the `compute_list_add_barrier` points for the harness).
//! Read-after-read needs no barrier.

use crate::error::{GraphError, Result};
use crate::pass::{PassDesc, PrewarmPriority};
use crate::resource::{Access, ResourceDesc, ResourceId, ResourceLifetime};
use std::collections::HashMap;

/// Which hazard a barrier (or a rejected schedule) is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HazardKind {
    ReadAfterWrite,
    WriteAfterWrite,
    WriteAfterRead,
}

fn hazard_between(prev: Access, next: Access) -> Option<HazardKind> {
    match (prev.writes(), next.reads(), next.writes()) {
        (true, true, _) => Some(HazardKind::ReadAfterWrite),
        (true, false, true) => Some(HazardKind::WriteAfterWrite),
        (false, _, true) => Some(HazardKind::WriteAfterRead),
        _ => None, // read -> read
    }
}

/// One automatic barrier: before `before_pass` (schedule index),
/// make `first_pass`'s access to `resource` visible/complete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Barrier {
    pub resource: ResourceId,
    pub resource_name: String,
    pub hazard: HazardKind,
    pub first_pass: String,
    pub second_pass: String,
    /// Schedule pass index the barrier is inserted before.
    pub before_pass: usize,
}

/// One step of the compiled schedule, in execution order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScheduleStep {
    /// Dispatch the pass at this schedule index.
    Dispatch { pass_index: usize, groups: [u32; 3] },
    /// Barrier covering these resources (indices into
    /// [`CompiledGraph::barriers`]); one step per dependent pass,
    /// however many resources hazard into it.
    Barrier { barriers: Vec<usize> },
}

/// Options for [`FrameGraph::compile`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompileOptions {
    /// Insert barriers automatically between dependent dispatches.
    /// When false, any hazard is a
    /// [`GraphError::HazardWithoutBarrier`] — useful for auditing a
    /// hand-synchronised schedule.
    pub auto_barriers: bool,
}

impl Default for CompileOptions {
    fn default() -> Self {
        Self { auto_barriers: true }
    }
}

/// One pipeline to prewarm, in drain order.
#[derive(Debug, Clone, PartialEq)]
pub struct PrewarmEntry {
    pub pass_name: String,
    pub shader: String,
    pub source_module: &'static str,
    pub priority: PrewarmPriority,
    pub estimated_compile_ms: f32,
}

/// PSO prewarm plan for a compiled graph: every pass's pipeline,
/// highest priority first (ties broken by schedule order, so the
/// passes that run first in the frame compile first).
///
/// Integration point: feed each entry to `tork_pso`'s
/// `PrewarmQueue::enqueue_with_estimate` (mapping
/// [`PrewarmPriority`] onto `tork_pso::Priority` by discriminant)
/// during loading, under that crate's per-frame budget. This crate
/// stays dependency-free; the plan is plain data.
#[derive(Debug, Clone, PartialEq)]
pub struct PrewarmPlan {
    pub entries: Vec<PrewarmEntry>,
    pub total_estimated_ms: f32,
}

impl PrewarmPlan {
    /// Entries that fit a compile-time budget, in drain order —
    /// the same hard-limit rule as `tork_pso` (an entry that does
    /// not fit the remaining budget is deferred, never started).
    pub fn within_budget(&self, budget_ms: f32) -> Vec<&PrewarmEntry> {
        let mut spent = 0.0f32;
        let mut out = Vec::new();
        for entry in &self.entries {
            if spent + entry.estimated_compile_ms <= budget_ms {
                spent += entry.estimated_compile_ms;
                out.push(entry);
            }
        }
        out
    }
}

/// A validated, scheduled frame graph.
#[derive(Debug, Clone, PartialEq)]
pub struct CompiledGraph {
    /// Passes in execution order.
    pub passes: Vec<PassDesc>,
    pub resources: Vec<ResourceDesc>,
    pub steps: Vec<ScheduleStep>,
    pub barriers: Vec<Barrier>,
    pub lifetimes: Vec<ResourceLifetime>,
}

impl CompiledGraph {
    pub fn pass_names(&self) -> Vec<&str> {
        self.passes.iter().map(|p| p.name.as_str()).collect()
    }

    /// Schedule index of a pass by name.
    pub fn pass_index(&self, name: &str) -> Option<usize> {
        self.passes.iter().position(|p| p.name == name)
    }

    pub fn lifetime(&self, name: &str) -> Option<&ResourceLifetime> {
        self.lifetimes.iter().find(|l| l.name == name)
    }

    /// Number of distinct transient alias slots (backing
    /// allocations) the frame needs.
    pub fn alias_slot_count(&self) -> u32 {
        self.lifetimes
            .iter()
            .filter_map(|l| l.alias_slot)
            .map(|s| s + 1)
            .max()
            .unwrap_or(0)
    }

    /// Peak transient bytes if every alias slot is sized to its
    /// largest member — the allocation the harness must reserve,
    /// versus the sum of all transient sizes without aliasing.
    pub fn aliased_transient_bytes(&self) -> u64 {
        let mut slot_sizes: HashMap<u32, u64> = HashMap::new();
        for (desc, life) in self.resources.iter().zip(self.lifetimes.iter()) {
            if let Some(slot) = life.alias_slot {
                let entry = slot_sizes.entry(slot).or_insert(0);
                *entry = (*entry).max(desc.size_bytes);
            }
        }
        slot_sizes.values().sum()
    }

    /// PSO prewarm plan for this graph (see [`PrewarmPlan`]).
    pub fn prewarm_plan(&self) -> PrewarmPlan {
        let mut indexed: Vec<(usize, &PassDesc)> = self.passes.iter().enumerate().collect();
        indexed.sort_by(|a, b| {
            b.1.prewarm_priority
                .cmp(&a.1.prewarm_priority)
                .then(a.0.cmp(&b.0))
        });
        let entries: Vec<PrewarmEntry> = indexed
            .into_iter()
            .map(|(_, p)| PrewarmEntry {
                pass_name: p.name.clone(),
                shader: p.shader.clone(),
                source_module: p.source_module,
                priority: p.prewarm_priority,
                estimated_compile_ms: p.estimated_compile_ms,
            })
            .collect();
        let total_estimated_ms = entries.iter().map(|e| e.estimated_compile_ms).sum();
        PrewarmPlan {
            entries,
            total_estimated_ms,
        }
    }
}

/// Builder for a frame graph. Declare resources first, then passes
/// that use them; [`FrameGraph::compile`] validates and schedules.
#[derive(Debug, Default)]
pub struct FrameGraph {
    resources: Vec<ResourceDesc>,
    resource_ids: HashMap<String, ResourceId>,
    passes: Vec<PassDesc>,
}

impl FrameGraph {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_resource(&mut self, desc: ResourceDesc) -> Result<ResourceId> {
        if self.resource_ids.contains_key(&desc.name) {
            return Err(GraphError::DuplicateResource { name: desc.name });
        }
        let id = ResourceId(self.resources.len() as u32);
        self.resource_ids.insert(desc.name.clone(), id);
        self.resources.push(desc);
        Ok(id)
    }

    pub fn resource_id(&self, name: &str) -> Option<ResourceId> {
        self.resource_ids.get(name).copied()
    }

    pub fn add_pass(&mut self, pass: PassDesc) -> Result<()> {
        if self.passes.iter().any(|p| p.name == pass.name) {
            return Err(GraphError::DuplicatePass { name: pass.name });
        }
        self.passes.push(pass);
        Ok(())
    }

    pub fn resource_count(&self) -> usize {
        self.resources.len()
    }

    pub fn pass_count(&self) -> usize {
        self.passes.len()
    }

    fn validate_passes(&self) -> Result<()> {
        for pass in &self.passes {
            if pass.workgroup.contains(&0) {
                return Err(GraphError::InvalidWorkgroup {
                    pass: pass.name.clone(),
                    workgroup: pass.workgroup,
                });
            }
            if pass.extent.contains(&0) {
                return Err(GraphError::EmptyDispatch {
                    pass: pass.name.clone(),
                    extent: pass.extent,
                });
            }
            let mut seen: Vec<ResourceId> = Vec::new();
            for u in &pass.uses {
                let Some(desc) = self.resources.get(u.resource.0 as usize) else {
                    return Err(GraphError::UndeclaredResource {
                        pass: pass.name.clone(),
                        resource: u.resource.0,
                    });
                };
                if seen.contains(&u.resource) {
                    return Err(GraphError::ConflictingUse {
                        pass: pass.name.clone(),
                        resource: desc.name.clone(),
                    });
                }
                seen.push(u.resource);
            }
            for dep in &pass.depends_on {
                if !self.passes.iter().any(|p| &p.name == dep) {
                    return Err(GraphError::UnknownDependency {
                        pass: pass.name.clone(),
                        dependency: dep.clone(),
                    });
                }
            }
        }
        Ok(())
    }

    /// Topological order honouring explicit `depends_on` edges;
    /// insertion order breaks ties, so a graph without explicit
    /// edges schedules exactly as declared.
    fn schedule_order(&self) -> Result<Vec<usize>> {
        let n = self.passes.len();
        let index_of: HashMap<&str, usize> = self
            .passes
            .iter()
            .enumerate()
            .map(|(i, p)| (p.name.as_str(), i))
            .collect();
        let mut indegree = vec![0usize; n];
        let mut edges: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (i, pass) in self.passes.iter().enumerate() {
            for dep in &pass.depends_on {
                let d = index_of[dep.as_str()];
                edges[d].push(i);
                indegree[i] += 1;
            }
        }
        let mut order = Vec::with_capacity(n);
        let mut done = vec![false; n];
        while order.len() < n {
            // Lowest insertion index with no pending dependency.
            let next = (0..n).find(|&i| !done[i] && indegree[i] == 0);
            let Some(i) = next else {
                let passes = (0..n)
                    .filter(|&i| !done[i])
                    .map(|i| self.passes[i].name.clone())
                    .collect();
                return Err(GraphError::Cycle { passes });
            };
            done[i] = true;
            order.push(i);
            for &m in &edges[i] {
                indegree[m] -= 1;
            }
        }
        Ok(order)
    }

    /// Validate, schedule, insert barriers, compute lifetimes and
    /// transient aliasing.
    pub fn compile(&self, options: CompileOptions) -> Result<CompiledGraph> {
        self.validate_passes()?;
        let order = self.schedule_order()?;
        let passes: Vec<PassDesc> = order.iter().map(|&i| self.passes[i].clone()).collect();

        // Walk the schedule once: uninitialized-read check, hazard
        // barriers, first/last use per resource.
        let mut steps: Vec<ScheduleStep> = Vec::new();
        let mut barriers: Vec<Barrier> = Vec::new();
        let mut last_access: HashMap<ResourceId, (usize, Access)> = HashMap::new();
        let mut written: Vec<bool> = vec![false; self.resources.len()];
        let mut first_use: Vec<Option<usize>> = vec![None; self.resources.len()];
        let mut last_use: Vec<Option<usize>> = vec![None; self.resources.len()];

        for (idx, pass) in passes.iter().enumerate() {
            let mut step_barriers: Vec<usize> = Vec::new();
            for u in &pass.uses {
                let desc = &self.resources[u.resource.0 as usize];
                if u.access.reads() && desc.is_transient() && !written[u.resource.0 as usize] {
                    return Err(GraphError::UninitializedRead {
                        pass: pass.name.clone(),
                        resource: desc.name.clone(),
                    });
                }
                if let Some(&(prev_idx, prev_access)) = last_access.get(&u.resource) {
                    if let Some(hazard) = hazard_between(prev_access, u.access) {
                        if !options.auto_barriers {
                            return Err(GraphError::HazardWithoutBarrier {
                                resource: desc.name.clone(),
                                first_pass: passes[prev_idx].name.clone(),
                                second_pass: pass.name.clone(),
                                hazard,
                            });
                        }
                        step_barriers.push(barriers.len());
                        barriers.push(Barrier {
                            resource: u.resource,
                            resource_name: desc.name.clone(),
                            hazard,
                            first_pass: passes[prev_idx].name.clone(),
                            second_pass: pass.name.clone(),
                            before_pass: idx,
                        });
                    }
                }
            }
            if !step_barriers.is_empty() {
                steps.push(ScheduleStep::Barrier {
                    barriers: step_barriers,
                });
            }
            steps.push(ScheduleStep::Dispatch {
                pass_index: idx,
                groups: pass.groups(),
            });
            for u in &pass.uses {
                let slot = u.resource.0 as usize;
                if first_use[slot].is_none() {
                    first_use[slot] = Some(idx);
                }
                last_use[slot] = Some(idx);
                if u.access.writes() {
                    written[slot] = true;
                }
                last_access.insert(u.resource, (idx, u.access));
            }
        }

        // Transient aliasing: greedy interval colouring in
        // first-use order. Two transients share a slot only when
        // their lifetimes are disjoint.
        let mut lifetimes: Vec<ResourceLifetime> = self
            .resources
            .iter()
            .enumerate()
            .map(|(i, desc)| ResourceLifetime {
                resource: ResourceId(i as u32),
                name: desc.name.clone(),
                first_use: first_use[i],
                last_use: last_use[i],
                alias_slot: None,
            })
            .collect();
        let mut transient_order: Vec<usize> = (0..self.resources.len())
            .filter(|&i| self.resources[i].is_transient() && first_use[i].is_some())
            .collect();
        transient_order.sort_by_key(|&i| (first_use[i].unwrap(), i));
        let mut slot_last_use: Vec<usize> = Vec::new();
        for i in transient_order {
            let first = first_use[i].unwrap();
            let slot = match slot_last_use.iter().position(|&last| last < first) {
                Some(s) => {
                    slot_last_use[s] = last_use[i].unwrap();
                    s
                }
                None => {
                    slot_last_use.push(last_use[i].unwrap());
                    slot_last_use.len() - 1
                }
            };
            lifetimes[i].alias_slot = Some(slot as u32);
        }

        Ok(CompiledGraph {
            passes,
            resources: self.resources.clone(),
            steps,
            barriers,
            lifetimes,
        })
    }
}
