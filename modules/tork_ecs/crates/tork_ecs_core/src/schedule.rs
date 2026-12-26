//! System schedule: named stages, priority ordering, registration
//! order as tiebreak (deterministic, Bevy-style).

pub type SystemFn = Box<dyn FnMut(&mut crate::World, f32) + Send>;

struct SystemEntry {
    name: &'static str,
    stage: &'static str,
    priority: i32,
    seq: u64,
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
            system: Some(Box::new(system)),
        });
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

    pub(crate) fn return_systems(&mut self, systems: Vec<(usize, SystemFn)>) {
        for (i, system) in systems {
            if i < self.systems.len() && self.systems[i].system.is_none() {
                self.systems[i].system = Some(system);
            }
        }
    }
}
