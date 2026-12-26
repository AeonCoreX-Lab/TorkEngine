//! Base automation job board.
//!
//! Creatures have per-kind work suitability (0 = cannot, 5 = master).
//! Jobs have a kind, a priority and an amount of work. Assignment is
//! greedy and deterministic: highest-priority job first, best
//! suitability (then fastest, then lowest id) creature wins — but
//! only creatures whose needs are met. The need solver runs first:
//! a hungry creature is sent to eat (if the base has food), an
//! exhausted one to sleep (if there is a free bed); only the rest
//! are available for work. Haulage is planned separately as loads
//! split by carry capacity with trip counts and ETAs.

use crate::clamp_f64;
use std::collections::BTreeMap;

pub type CreatureId = u32;
pub type JobId = u32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum WorkKind {
    Planting,
    Watering,
    Harvesting,
    Mining,
    Lumber,
    Crafting,
    Cooking,
    Medicine,
    Hauling,
    Powering,
}

impl WorkKind {
    pub const ALL: [WorkKind; 10] = [
        WorkKind::Planting,
        WorkKind::Watering,
        WorkKind::Harvesting,
        WorkKind::Mining,
        WorkKind::Lumber,
        WorkKind::Crafting,
        WorkKind::Cooking,
        WorkKind::Medicine,
        WorkKind::Hauling,
        WorkKind::Powering,
    ];
}

/// What a creature should be doing right now, per the need solver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NeedAction {
    Work,
    Eat,
    Sleep,
    /// Needs are unmet but the base cannot satisfy them (no food /
    /// no bed): the creature idles and the base has a problem the
    /// UI should surface.
    IdleUnmet,
}

/// Satiety/energy at or below this triggers the need.
pub const HUNGER_THRESHOLD: f64 = 0.25;
pub const ENERGY_THRESHOLD: f64 = 0.20;

#[derive(Debug, Clone)]
pub struct Creature {
    pub id: CreatureId,
    pub name: String,
    /// Suitability 0..=5 per work kind (missing = 0, cannot do it).
    pub suitability: BTreeMap<WorkKind, u8>,
    /// 0 = starving, 1 = full.
    pub satiety: f64,
    /// 0 = exhausted, 1 = fully rested.
    pub energy: f64,
    /// Work speed multiplier.
    pub speed: f64,
    /// Haulage carry capacity in kg.
    pub carry_capacity_kg: f64,
    pub position: [f32; 3],
}

impl Creature {
    pub fn new(id: CreatureId, name: &str) -> Creature {
        Creature {
            id,
            name: name.to_string(),
            suitability: BTreeMap::new(),
            satiety: 1.0,
            energy: 1.0,
            speed: 1.0,
            carry_capacity_kg: 20.0,
            position: [0.0; 3],
        }
    }

    pub fn with_suitability(mut self, kind: WorkKind, level: u8) -> Creature {
        self.suitability.insert(kind, level.min(5));
        self
    }

    pub fn suitability_for(&self, kind: WorkKind) -> u8 {
        self.suitability.get(&kind).copied().unwrap_or(0)
    }

    /// Work units per hour at a job of `kind`: suitability is the
    /// dominant term, speed scales it. Level 0 = cannot work.
    pub fn work_rate(&self, kind: WorkKind) -> f64 {
        let level = self.suitability_for(kind) as f64;
        if level == 0.0 {
            0.0
        } else {
            level * 10.0 * self.speed.max(0.0)
        }
    }

    /// The need this creature has right now, ignoring base resources.
    pub fn pressing_need(&self) -> Option<NeedAction> {
        // Sleep wins over food when both are critical: an exhausted
        // creature collapses before it starves.
        if self.energy <= ENERGY_THRESHOLD {
            Some(NeedAction::Sleep)
        } else if self.satiety <= HUNGER_THRESHOLD {
            Some(NeedAction::Eat)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone)]
pub struct Job {
    pub id: JobId,
    pub kind: WorkKind,
    /// Higher runs first.
    pub priority: u8,
    /// Minimum suitability level required.
    pub required_level: u8,
    /// Work units remaining.
    pub work_remaining: f64,
    pub position: [f32; 3],
    pub assigned: Option<CreatureId>,
}

impl Job {
    pub fn new(id: JobId, kind: WorkKind, priority: u8, work_units: f64) -> Job {
        Job {
            id,
            kind,
            priority,
            required_level: 1,
            work_remaining: work_units.max(0.0),
            position: [0.0; 3],
            assigned: None,
        }
    }

    pub fn is_complete(&self) -> bool {
        self.work_remaining <= 0.0
    }
}

/// Base resources the need solver spends.
#[derive(Debug, Clone, Copy, Default)]
pub struct BaseResources {
    pub food_units: f64,
    pub beds: u32,
}

/// Result of one assignment pass.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AssignmentReport {
    /// (job, creature) pairs newly assigned.
    pub assignments: Vec<(JobId, CreatureId)>,
    /// Creatures sent to eat / sleep by the need solver.
    pub eating: Vec<CreatureId>,
    pub sleeping: Vec<CreatureId>,
    /// Creatures with unmet needs (no food / no bed available).
    pub unmet: Vec<CreatureId>,
    /// Jobs nobody available could take.
    pub unfilled_jobs: Vec<JobId>,
}

#[derive(Debug, Default)]
pub struct JobBoard {
    creatures: BTreeMap<CreatureId, Creature>,
    jobs: BTreeMap<JobId, Job>,
    pub resources: BaseResources,
}

impl JobBoard {
    pub fn new(resources: BaseResources) -> JobBoard {
        JobBoard {
            creatures: BTreeMap::new(),
            jobs: BTreeMap::new(),
            resources,
        }
    }

    pub fn add_creature(&mut self, creature: Creature) {
        self.creatures.insert(creature.id, creature);
    }

    pub fn add_job(&mut self, job: Job) {
        self.jobs.insert(job.id, job);
    }

    pub fn creature(&self, id: CreatureId) -> Option<&Creature> {
        self.creatures.get(&id)
    }

    pub fn creature_mut(&mut self, id: CreatureId) -> Option<&mut Creature> {
        self.creatures.get_mut(&id)
    }

    pub fn job(&self, id: JobId) -> Option<&Job> {
        self.jobs.get(&id)
    }

    pub fn job_count(&self) -> usize {
        self.jobs.len()
    }

    /// Solve needs, then assign available creatures to jobs.
    ///
    /// Deterministic: needs are served worst-first (lowest
    /// energy/satiety, then lowest id); jobs run priority-desc,
    /// then lowest id; each job takes the highest-suitability free
    /// creature (ties: faster, then lowest id). Eating consumes one
    /// food unit and restores satiety; sleeping claims a bed for
    /// this pass and restores energy — both applied immediately so
    /// the next pass sees a fed/rested creature.
    pub fn assign(&mut self) -> AssignmentReport {
        let mut report = AssignmentReport::default();

        // --- Need solver ---
        let mut needy: Vec<(CreatureId, NeedAction, f64)> = self
            .creatures
            .values()
            .filter_map(|c| {
                c.pressing_need().map(|need| {
                    let severity = match need {
                        NeedAction::Sleep => c.energy,
                        _ => c.satiety,
                    };
                    (c.id, need, severity)
                })
            })
            .collect();
        needy.sort_by(|a, b| {
            a.2.partial_cmp(&b.2)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.0.cmp(&b.0))
        });
        let mut beds_free = self.resources.beds;
        let mut busy: Vec<CreatureId> = Vec::new();
        for (id, need, _) in needy {
            match need {
                NeedAction::Eat if self.resources.food_units >= 1.0 => {
                    self.resources.food_units -= 1.0;
                    if let Some(c) = self.creatures.get_mut(&id) {
                        c.satiety = 1.0;
                    }
                    report.eating.push(id);
                    busy.push(id);
                }
                NeedAction::Sleep if beds_free > 0 => {
                    beds_free -= 1;
                    if let Some(c) = self.creatures.get_mut(&id) {
                        c.energy = 1.0;
                    }
                    report.sleeping.push(id);
                    busy.push(id);
                }
                _ => {
                    report.unmet.push(id);
                    busy.push(id);
                }
            }
        }

        // Creatures already on a job stay on it.
        for job in self.jobs.values() {
            if let Some(cid) = job.assigned {
                if !busy.contains(&cid) {
                    busy.push(cid);
                }
            }
        }

        // --- Job assignment ---
        let mut open: Vec<JobId> = self
            .jobs
            .values()
            .filter(|j| j.assigned.is_none() && !j.is_complete())
            .map(|j| j.id)
            .collect();
        open.sort_by(|a, b| {
            let (ja, jb) = (&self.jobs[a], &self.jobs[b]);
            jb.priority.cmp(&ja.priority).then(a.cmp(b))
        });
        for job_id in open {
            let (kind, required) = {
                let j = &self.jobs[&job_id];
                (j.kind, j.required_level)
            };
            let best = self
                .creatures
                .values()
                .filter(|c| !busy.contains(&c.id) && c.suitability_for(kind) >= required.max(1))
                .max_by(|a, b| {
                    a.suitability_for(kind)
                        .cmp(&b.suitability_for(kind))
                        .then(
                            a.speed
                                .partial_cmp(&b.speed)
                                .unwrap_or(std::cmp::Ordering::Equal),
                        )
                        // max_by picks the last maximum; invert id so
                        // the lowest id wins ties deterministically.
                        .then(b.id.cmp(&a.id))
                })
                .map(|c| c.id);
            match best {
                Some(cid) => {
                    self.jobs.get_mut(&job_id).unwrap().assigned = Some(cid);
                    busy.push(cid);
                    report.assignments.push((job_id, cid));
                }
                None => report.unfilled_jobs.push(job_id),
            }
        }
        report
    }

    /// Advance work by `dt_hours`: assigned creatures burn satiety
    /// and energy and progress their jobs. Returns completed job ids
    /// (removed from the board, creatures freed).
    pub fn step(&mut self, dt_hours: f64) -> Vec<JobId> {
        let dt = clamp_f64(dt_hours, 0.0, 24.0 * 30.0);
        let mut completed = Vec::new();
        if dt == 0.0 {
            return completed;
        }
        let job_ids: Vec<JobId> = self.jobs.keys().copied().collect();
        for job_id in job_ids {
            let (kind, cid) = match self.jobs.get(&job_id) {
                Some(j) => (j.kind, j.assigned),
                None => continue,
            };
            if let Some(cid) = cid {
                let rate = self
                    .creatures
                    .get(&cid)
                    .map(|c| c.work_rate(kind))
                    .unwrap_or(0.0);
                if let Some(job) = self.jobs.get_mut(&job_id) {
                    job.work_remaining -= rate * dt;
                }
                if let Some(c) = self.creatures.get_mut(&cid) {
                    c.satiety = clamp_f64(c.satiety - 0.04 * dt, 0.0, 1.0);
                    c.energy = clamp_f64(c.energy - 0.06 * dt, 0.0, 1.0);
                }
            }
            if self.jobs.get(&job_id).map(|j| j.is_complete()).unwrap_or(false) {
                self.jobs.remove(&job_id);
                completed.push(job_id);
            }
        }
        completed
    }

    /// Unassign a job (player reprioritised, creature recalled).
    pub fn unassign(&mut self, job_id: JobId) {
        if let Some(j) = self.jobs.get_mut(&job_id) {
            j.assigned = None;
        }
    }
}

// ---------------------------------------------------------------------
// Haulage logistics
// ---------------------------------------------------------------------

/// Move `kg` of an item from one point to another.
#[derive(Debug, Clone)]
pub struct HaulTask {
    pub id: u32,
    pub item_id: u32,
    pub kg: f64,
    pub from: [f32; 3],
    pub to: [f32; 3],
    pub priority: u8,
}

/// One carrier's share of a haul task.
#[derive(Debug, Clone, PartialEq)]
pub struct HaulAssignment {
    pub task_id: u32,
    pub creature_id: CreatureId,
    /// Trips this carrier must make (load split by capacity).
    pub trips: u32,
    /// kg on the final (possibly partial) trip.
    pub last_load_kg: f64,
    /// Round-trip distance per trip in world units.
    pub round_trip_distance: f64,
    /// Estimated hours for all trips at the carrier's speed.
    pub eta_hours: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct HaulPlan {
    pub assignments: Vec<HaulAssignment>,
    /// Tasks nobody could haul (no Hauling suitability / capacity).
    pub unassigned_tasks: Vec<u32>,
    pub total_trips: u32,
    /// Makespan estimate: the slowest carrier's total time.
    pub makespan_hours: f64,
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f64 {
    let dx = (b[0] - a[0]) as f64;
    let dy = (b[1] - a[1]) as f64;
    let dz = (b[2] - a[2]) as f64;
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// Plan haulage: tasks in priority order, each given whole to the
/// suitable carrier who would finish it soonest (capacity splits it
/// into trips; suitability scales walking speed). One task per
/// carrier per plan — re-plan as carriers free up.
pub fn plan_haulage(creatures: &[Creature], tasks: &[HaulTask]) -> HaulPlan {
    let mut plan = HaulPlan::default();
    let mut order: Vec<&HaulTask> = tasks.iter().collect();
    order.sort_by(|a, b| b.priority.cmp(&a.priority).then(a.id.cmp(&b.id)));
    let mut used: Vec<CreatureId> = Vec::new();
    let mut carrier_time: BTreeMap<CreatureId, f64> = BTreeMap::new();

    for task in order {
        let kg = task.kg.max(0.0);
        let round_trip = 2.0 * dist(task.from, task.to);
        let best = creatures
            .iter()
            .filter(|c| {
                !used.contains(&c.id)
                    && c.suitability_for(WorkKind::Hauling) >= 1
                    && c.carry_capacity_kg > 0.0
            })
            .map(|c| {
                let trips = if kg == 0.0 {
                    1
                } else {
                    (kg / c.carry_capacity_kg).ceil() as u32
                };
                // Base walk 4 units/s scaled by speed & suitability.
                let walk = 4.0 * c.speed.max(0.1)
                    * (0.7 + 0.1 * c.suitability_for(WorkKind::Hauling) as f64);
                let eta_hours = trips as f64 * round_trip / walk / 3600.0;
                (c, trips, eta_hours)
            })
            .min_by(|a, b| {
                a.2.partial_cmp(&b.2)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then(a.0.id.cmp(&b.0.id))
            });
        match best {
            Some((c, trips, eta_hours)) => {
                let last_load = if kg == 0.0 {
                    0.0
                } else {
                    kg - (trips as f64 - 1.0) * c.carry_capacity_kg
                };
                plan.total_trips += trips;
                *carrier_time.entry(c.id).or_insert(0.0) += eta_hours;
                used.push(c.id);
                plan.assignments.push(HaulAssignment {
                    task_id: task.id,
                    creature_id: c.id,
                    trips,
                    last_load_kg: last_load,
                    round_trip_distance: round_trip,
                    eta_hours,
                });
            }
            None => plan.unassigned_tasks.push(task.id),
        }
    }
    plan.makespan_hours = carrier_time.values().copied().fold(0.0, f64::max);
    plan
}
