//! System schedule: named stages, priority ordering, registration
//! order as tiebreak (deterministic, Bevy-style), run conditions
//! (state gating), and access declarations with conflict-free batch
//! planning for parallel execution.

use crate::storage::ComponentId;

/// Declared component access of a system (Bevy-style): two systems
/// conflict when one writes something the other reads or writes.
#[derive(Clone, Default, Debug)]
pub struct Access {
    pub reads: Vec<ComponentId>,
    pub writes: Vec<ComponentId>,
}

impl Access {
    pub fn new() -> Self { Self::default() }
    pub fn read(mut self, id: ComponentId) -> Self { self.reads.push(id); self }
    pub fn write(mut self, id: ComponentId) -> Self { self.writes.push(id); self }
    pub fn conflicts_with(&self, other: &Access) -> bool {
        self.writes.iter().any(|w| other.reads.contains(w) || other.writes.contains(w))
            || other.writes.iter().any(|w| self.reads.contains(w))
    }
}

pub type RunCondition = Box<dyn Fn(&crate::World) -> bool + Send + Sync>;

pub type SystemFn = Box<dyn FnMut(&mut crate::World, f32) + Send>;

struct SystemEntry {
    name: &'static str,
    stage: &'static str,
    priority: i32,
    seq: u64,
    access: Access,
    condition: Option<RunCondition>,
    system: Option<SystemFn>,
}

#[derive(Default)]
pub struct Schedule {
    systems: Vec<SystemEntry>,
    seq: u64,
}

impl Schedule {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(
        &mut self,
        name: &'static str,
        stage: &'static str,
        priority: i32,
        system: impl FnMut(&mut crate::World, f32) + Send + 'static,
    ) {
        self.seq += 1;
        self.systems.push(SystemEntry {
            name,
            stage,
            priority,
            seq: self.seq,
            access: Access::default(),
            condition: None,
            system: Some(Box::new(system)),
        });
    }

    /// Add a system with declared access and an optional run
    /// condition (e.g. only while the game state is Playing).
    pub fn add_with(
        &mut self,
        name: &'static str,
        stage: &'static str,
        priority: i32,
        access: Access,
        condition: Option<RunCondition>,
        system: impl FnMut(&mut crate::World, f32) + Send + 'static,
    ) {
        self.seq += 1;
        self.systems.push(SystemEntry {
            name,
            stage,
            priority,
            seq: self.seq,
            access,
            condition,
            system: Some(Box::new(system)),
        });
    }

    /// Conflict-free batches for a stage, in execution order: systems
    /// in one batch may run in parallel; batches run sequentially.
    /// Greedy first-fit by priority order (deterministic).
    pub fn parallel_batches(&self, stage: &str) -> Vec<Vec<&'static str>> {
        let mut order: Vec<usize> = self.systems.iter().enumerate()
            .filter(|(_, s)| s.stage == stage).map(|(i, _)| i).collect();
        order.sort_by_key(|&i| (self.systems[i].priority, self.systems[i].seq));
        let mut batches: Vec<Vec<usize>> = Vec::new();
        for i in order {
            let mut placed = false;
            for batch in batches.iter_mut() {
                if batch.iter().all(|&j| !self.systems[i].access.conflicts_with(&self.systems[j].access)) {
                    batch.push(i);
                    placed = true;
                    break;
                }
            }
            if !placed { batches.push(vec![i]); }
        }
        batches.iter().map(|b| b.iter().map(|&i| self.systems[i].name).collect()).collect()
    }

    pub fn system_names(&self, stage: &str) -> Vec<&'static str> {
        let mut entries: Vec<&SystemEntry> =
            self.systems.iter().filter(|s| s.stage == stage).collect();
        entries.sort_by_key(|s| (s.priority, s.seq));
        entries.iter().map(|s| s.name).collect()
    }

    /// Take the stage's systems out (so they can receive &mut World),
    /// in execution order, tagged with their slot index.
    pub(crate) fn take_stage(&mut self, stage: &str) -> Vec<(usize, SystemFn)> {
        let mut order: Vec<usize> = self
            .systems
            .iter()
            .enumerate()
            .filter(|(_, s)| s.stage == stage)
            .map(|(i, _)| i)
            .collect();
        order.sort_by_key(|&i| (self.systems[i].priority, self.systems[i].seq));
        order
            .into_iter()
            .filter_map(|i| self.systems[i].system.take().map(|f| (i, f)))
            .collect()
    }

    /// Like take_stage, but only systems whose run condition passes.
    pub(crate) fn take_stage_where(
        &mut self,
        stage: &str,
        world: &crate::World,
    ) -> Vec<(usize, SystemFn)> {
        let mut order: Vec<usize> = self.systems.iter().enumerate()
            .filter(|(_, s)| s.stage == stage)
            .filter(|(_, s)| s.condition.as_ref().map(|c| c(world)).unwrap_or(true))
            .map(|(i, _)| i).collect();
        order.sort_by_key(|&i| (self.systems[i].priority, self.systems[i].seq));
        order.into_iter()
            .filter_map(|i| self.systems[i].system.take().map(|f| (i, f)))
            .collect()
    }

    pub(crate) fn return_systems(&mut self, systems: Vec<(usize, SystemFn)>) {
        for (i, system) in systems {
            if i < self.systems.len() && self.systems[i].system.is_none() {
                self.systems[i].system = Some(system);
            }
        }
    }
}
