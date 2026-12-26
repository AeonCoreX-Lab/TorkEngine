//! Interest filtering: a client only receives entities near it.
//!
//! [`InterestFilter`] is the stateless radius test.
//! [`InterestSet`] is the per-client stateful version with
//! hysteresis — entities enter at `enter_radius` and leave at
//! the larger `exit_radius`, so an entity hovering on the
//! boundary does not flicker in and out of replication every
//! tick. `update` reports entered/exited ids; the replication
//! module turns exits into removal entries in the delta.

use crate::state::{EntityId, SessionState};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InterestFilter {
    pub center: [f32; 3],
    pub radius: f32,
}

impl InterestFilter {
    pub fn new(center: [f32; 3], radius: f32) -> Self {
        Self {
            center,
            radius: radius.max(0.0),
        }
    }

    pub fn contains(&self, position: [f32; 3]) -> bool {
        distance_squared(self.center, position) <= self.radius * self.radius
    }

    /// Ids of entities inside the radius, in id order.
    pub fn visible_ids(&self, state: &SessionState) -> BTreeSet<EntityId> {
        state
            .entities
            .values()
            .filter(|e| self.contains(e.position))
            .map(|e| e.id)
            .collect()
    }
}

pub fn distance_squared(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    dx * dx + dy * dy + dz * dz
}

/// What changed in a client's visible set on one update.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InterestChange {
    pub entered: Vec<EntityId>,
    pub exited: Vec<EntityId>,
}

#[derive(Clone, Debug)]
pub struct InterestSet {
    pub enter_radius: f32,
    pub exit_radius: f32,
    visible: BTreeSet<EntityId>,
}

impl InterestSet {
    /// `exit_radius` is clamped to at least `enter_radius`.
    pub fn new(enter_radius: f32, exit_radius: f32) -> Self {
        let enter_radius = enter_radius.max(0.0);
        Self {
            enter_radius,
            exit_radius: exit_radius.max(enter_radius),
            visible: BTreeSet::new(),
        }
    }

    pub fn visible(&self) -> &BTreeSet<EntityId> {
        &self.visible
    }

    pub fn is_visible(&self, id: EntityId) -> bool {
        self.visible.contains(&id)
    }

    /// Recompute visibility around `center`. Entities that were
    /// deleted from the state count as exited.
    pub fn update(&mut self, state: &SessionState, center: [f32; 3]) -> InterestChange {
        let enter = InterestFilter::new(center, self.enter_radius);
        let exit = InterestFilter::new(center, self.exit_radius);
        let mut change = InterestChange::default();
        let mut next = BTreeSet::new();
        for entity in state.entities.values() {
            let was_visible = self.visible.contains(&entity.id);
            let now_visible = if was_visible {
                exit.contains(entity.position)
            } else {
                enter.contains(entity.position)
            };
            if now_visible {
                next.insert(entity.id);
                if !was_visible {
                    change.entered.push(entity.id);
                }
            } else if was_visible {
                change.exited.push(entity.id);
            }
        }
        for id in &self.visible {
            if !state.entities.contains_key(id) {
                change.exited.push(*id);
            }
        }
        change.exited.sort_unstable();
        change.exited.dedup();
        self.visible = next;
        change
    }

    /// Forget everything (client reconnected; next update reports
    /// the full visible set as entered).
    pub fn reset(&mut self) {
        self.visible.clear();
    }
}
