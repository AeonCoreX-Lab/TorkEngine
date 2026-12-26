//! TorkWorld: Bevy-inspired ECS world in Rust.
//!
//! Data-oriented storage: each component type is a sparse column
//! (entity id -> Variant), so systems iterate only the data they touch.
//! Entities are 64-bit handles: high 32 bits generation, low 32 bits id.
//! A stale handle (despawned, id since reused) never resolves.
//!
//! State lives behind a RefCell and every method takes &self, so a
//! GDScript system may call back into the world while run_schedule is
//! on the stack (no borrow is held across system calls).

use godot::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;

struct SystemEntry {
    name: StringName,
    stage: StringName,
    priority: i64,
    seq: i64,
    callable: Callable,
}

enum Command {
    Spawn(VarDictionary),
    Despawn(i64),
}

#[derive(Default)]
struct Inner {
    columns: HashMap<StringName, HashMap<i64, Variant>>,
    generations: HashMap<i64, i64>,
    alive: HashMap<i64, bool>,
    free_ids: Vec<i64>,
    next_id: i64,
    systems: Vec<SystemEntry>,
    system_seq: i64,
    tick: i64,
    changed: HashMap<StringName, HashMap<i64, i64>>,
    resources: HashMap<StringName, Variant>,
    events: HashMap<StringName, Vec<Variant>>,
    events_prev: HashMap<StringName, Vec<Variant>>,
    commands: Vec<Command>,
    last_applied_spawns: Vec<i64>,
}

fn make_handle(id: i64, generation: i64) -> i64 {
    (generation << 32) | id
}
fn handle_id(handle: i64) -> i64 {
    handle & 0xFFFF_FFFF
}
fn handle_generation(handle: i64) -> i64 {
    handle >> 32
}

impl Inner {
    fn is_alive(&self, handle: i64) -> bool {
        let id = handle_id(handle);
        self.alive.get(&id).copied().unwrap_or(false)
            && self.generations.get(&id).copied().unwrap_or(0) == handle_generation(handle)
    }

    fn set_component(&mut self, handle: i64, name: StringName, value: Variant) -> bool {
        if !self.is_alive(handle) {
            return false;
        }
        let id = handle_id(handle);
        self.columns.entry(name.clone()).or_default().insert(id, value);
        self.changed.entry(name).or_default().insert(id, self.tick);
        true
    }

    fn spawn(&mut self, components: VarDictionary) -> i64 {
        let id = if let Some(reused) = self.free_ids.pop() {
            *self.generations.entry(reused).or_insert(0) += 1;
            reused
        } else {
            let id = self.next_id;
            self.next_id += 1;
            self.generations.insert(id, 1);
            id
        };
        self.alive.insert(id, true);
        let handle = make_handle(id, self.generations[&id]);
        for (key, value) in components.iter_shared() {
            if let Ok(name) = key.try_to::<StringName>() {
                self.set_component(handle, name, value);
            }
        }
        handle
    }

    fn despawn(&mut self, handle: i64) -> bool {
        if !self.is_alive(handle) {
            return false;
        }
        let id = handle_id(handle);
        self.alive.insert(id, false);
        for column in self.columns.values_mut() {
            column.remove(&id);
        }
        for stamps in self.changed.values_mut() {
            stamps.remove(&id);
        }
        self.free_ids.push(id);
        true
    }

    fn apply_commands(&mut self) {
        self.last_applied_spawns.clear();
        for command in std::mem::take(&mut self.commands) {
            match command {
                Command::Spawn(components) => {
                    let handle = self.spawn(components);
                    self.last_applied_spawns.push(handle);
                }
                Command::Despawn(handle) => {
                    self.despawn(handle);
                }
            }
        }
    }
}

#[derive(GodotClass)]
#[class(base=RefCounted)]
pub struct TorkWorld {
    inner: RefCell<Inner>,
    #[allow(dead_code)]
    base: Base<RefCounted>,
}

#[godot_api]
impl IRefCounted for TorkWorld {
    fn init(base: Base<RefCounted>) -> Self {
        Self {
            inner: RefCell::new(Inner {
                next_id: 1,
                ..Inner::default()
            }),
            base,
        }
    }
}

#[godot_api]
impl TorkWorld {
    #[func]
    pub(crate) fn spawn(&self, components: VarDictionary) -> i64 {
        self.inner.borrow_mut().spawn(components)
    }

    #[func]
    pub(crate) fn is_alive(&self, handle: i64) -> bool {
        self.inner.borrow().is_alive(handle)
    }

    #[func]
    pub(crate) fn despawn(&self, handle: i64) -> bool {
        self.inner.borrow_mut().despawn(handle)
    }

    #[func]
    pub(crate) fn entity_count(&self) -> i64 {
        self.inner.borrow().alive.values().filter(|&&a| a).count() as i64
    }

    #[func]
    pub(crate) fn set_component(&self, handle: i64, name: StringName, value: Variant) -> bool {
        self.inner.borrow_mut().set_component(handle, name, value)
    }

    #[func]
    pub(crate) fn get_component(&self, handle: i64, name: StringName) -> Variant {
        let inner = self.inner.borrow();
        if !inner.is_alive(handle) {
            return Variant::nil();
        }
        inner
            .columns
            .get(&name)
            .and_then(|c| c.get(&handle_id(handle)))
            .cloned()
            .unwrap_or_else(Variant::nil)
    }

    #[func]
    pub(crate) fn has_component(&self, handle: i64, name: StringName) -> bool {
        let inner = self.inner.borrow();
        inner.is_alive(handle)
            && inner
                .columns
                .get(&name)
                .map(|c| c.contains_key(&handle_id(handle)))
                .unwrap_or(false)
    }

    #[func]
    pub(crate) fn remove_component(&self, handle: i64, name: StringName) -> bool {
        let mut inner = self.inner.borrow_mut();
        if !inner.is_alive(handle) {
            return false;
        }
        match inner.columns.get_mut(&name) {
            Some(column) => column.remove(&handle_id(handle)).is_some(),
            None => false,
        }
    }

    /// All live handles carrying every named component, sorted by entity
    /// id so iteration order is deterministic across runs and platforms.
    #[func]
    pub(crate) fn query(&self, names: Array<Variant>) -> PackedInt64Array {
        let inner = self.inner.borrow();
        let mut result = PackedInt64Array::new();
        let names: Vec<StringName> = names.iter_shared().filter_map(|v| v.try_to::<StringName>().ok()).collect();
        if names.is_empty() {
            let mut ids: Vec<i64> = inner
                .alive
                .iter()
                .filter(|(_, &a)| a)
                .map(|(&id, _)| id)
                .collect();
            ids.sort_unstable();
            for id in ids {
                result.push(make_handle(id, inner.generations[&id]));
            }
            return result;
        }
        // Start from the smallest column to minimise membership checks.
        let mut smallest: Option<&HashMap<i64, Variant>> = None;
        for name in &names {
            match inner.columns.get(name) {
                None => return result,
                Some(column) => {
                    if smallest.map(|s| column.len() < s.len()).unwrap_or(true) {
                        smallest = Some(column);
                    }
                }
            }
        }
        let mut ids: Vec<i64> = smallest
            .unwrap()
            .keys()
            .copied()
            .filter(|id| {
                inner.alive.get(id).copied().unwrap_or(false)
                    && names.iter().all(|n| {
                        inner
                            .columns
                            .get(n)
                            .map(|c| c.contains_key(id))
                            .unwrap_or(false)
                    })
            })
            .collect();
        ids.sort_unstable();
        for id in ids {
            result.push(make_handle(id, inner.generations[&id]));
        }
        result
    }

    /// Register a system: callable(world, delta). Systems run by
    /// (priority, registration order) within their stage.
    #[func]
    pub(crate) fn add_system(
        &self,
        system_name: StringName,
        callable: Callable,
        stage: StringName,
        priority: i64,
    ) {
        let mut inner = self.inner.borrow_mut();
        inner.system_seq += 1;
        let seq = inner.system_seq;
        inner.systems.push(SystemEntry {
            name: system_name,
            stage,
            priority,
            seq,
            callable,
        });
    }

    #[func]
    pub(crate) fn run_schedule(&self, stage: StringName, delta: f64) {
        let callables: Vec<Callable> = {
            let mut inner = self.inner.borrow_mut();
            inner.tick += 1;
            let mut entries: Vec<&SystemEntry> =
                inner.systems.iter().filter(|s| s.stage == stage).collect();
            entries.sort_by_key(|s| (s.priority, s.seq));
            entries.iter().map(|s| s.callable.clone()).collect()
        }; // borrow released: systems may call back into the world
        let world_gd = self.to_gd();
        for callable in callables {
            callable.call(&[world_gd.to_variant(), delta.to_variant()]);
        }
        let mut inner = self.inner.borrow_mut();
        inner.apply_commands();
        inner.events_prev = std::mem::take(&mut inner.events);
    }

    #[func]
    pub(crate) fn system_names(&self, stage: StringName) -> Array<StringName> {
        let inner = self.inner.borrow();
        let mut entries: Vec<&SystemEntry> =
            inner.systems.iter().filter(|s| s.stage == stage).collect();
        entries.sort_by_key(|s| (s.priority, s.seq));
        let mut names = Array::new();
        for entry in entries {
            names.push(&entry.name);
        }
        names
    }

    // --- Change detection (Bevy Changed<T> idea) ---
    #[func]
    pub(crate) fn current_tick(&self) -> i64 {
        self.inner.borrow().tick
    }

    #[func]
    pub(crate) fn changed_since(&self, name: StringName, since_tick: i64) -> PackedInt64Array {
        let inner = self.inner.borrow();
        let mut result = PackedInt64Array::new();
        if let Some(stamps) = inner.changed.get(&name) {
            let mut ids: Vec<i64> = stamps
                .iter()
                .filter(|(id, &t)| {
                    t > since_tick && inner.alive.get(id).copied().unwrap_or(false)
                })
                .map(|(&id, _)| id)
                .collect();
            ids.sort_unstable();
            for id in ids {
                result.push(make_handle(id, inner.generations[&id]));
            }
        }
        result
    }

    // --- Resources: named singletons (clock, weather, economy) ---
    #[func]
    pub(crate) fn set_resource(&self, name: StringName, value: Variant) {
        self.inner.borrow_mut().resources.insert(name, value);
    }

    #[func]
    pub(crate) fn get_resource(&self, name: StringName) -> Variant {
        self.inner
            .borrow()
            .resources
            .get(&name)
            .cloned()
            .unwrap_or_else(Variant::nil)
    }

    #[func]
    pub(crate) fn has_resource(&self, name: StringName) -> bool {
        self.inner.borrow().resources.contains_key(&name)
    }

    // --- Events: send during a tick, readable until end of next run ---
    #[func]
    pub(crate) fn send_event(&self, name: StringName, payload: Variant) {
        self.inner
            .borrow_mut()
            .events
            .entry(name)
            .or_default()
            .push(payload);
    }

    #[func]
    pub(crate) fn read_events(&self, name: StringName) -> Array<Variant> {
        let inner = self.inner.borrow();
        let mut out = Array::new();
        if let Some(events) = inner.events_prev.get(&name) {
            for event in events {
                out.push(event);
            }
        }
        if let Some(events) = inner.events.get(&name) {
            for event in events {
                out.push(event);
            }
        }
        out
    }

    // --- Deferred commands: safe spawn/despawn from inside systems ---
    #[func]
    pub(crate) fn queue_spawn(&self, components: VarDictionary) {
        self.inner.borrow_mut().commands.push(Command::Spawn(components));
    }

    #[func]
    pub(crate) fn queue_despawn(&self, handle: i64) {
        self.inner.borrow_mut().commands.push(Command::Despawn(handle));
    }

    #[func]
    pub(crate) fn apply_commands(&self) {
        self.inner.borrow_mut().apply_commands();
    }

    #[func]
    pub(crate) fn last_applied_spawns(&self) -> PackedInt64Array {
        PackedInt64Array::from(&self.inner.borrow().last_applied_spawns[..])
    }

    /// Native fast path: position += velocity * delta for every entity
    /// carrying both Vector2 components, entirely in Rust.
    #[func]
    pub(crate) fn step_movement(&self, delta: f64) {
        let mut inner = self.inner.borrow_mut();
        let velocities: HashMap<i64, Vector2> =
            match inner.columns.get(&StringName::from("velocity")) {
                Some(column) => column
                    .iter()
                    .filter_map(|(&id, v)| v.try_to::<Vector2>().ok().map(|vel| (id, vel)))
                    .collect(),
                None => return,
            };
        if let Some(positions) = inner.columns.get_mut(&StringName::from("position")) {
            for (id, value) in positions.iter_mut() {
                if let (Ok(pos), Some(vel)) = (value.try_to::<Vector2>(), velocities.get(id)) {
                    *value = (pos + *vel * delta as f32).to_variant();
                }
            }
        }
    }
}
