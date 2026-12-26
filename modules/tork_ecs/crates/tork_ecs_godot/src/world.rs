//! TorkWorld: GDScript-facing ECS world over tork_ecs_core archetype
//! storage. Components are dynamic Variant columns registered by name;
//! systems are GDScript callables; resources/events are dynamic.
//! State behind a RefCell so systems can call back into the world.

use godot::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;
use tork_ecs_core::{ComponentId, Entity, World as CoreWorld};

/// Variant is not Send/Sync in godot-rust. The binding contract is
/// main-thread only (GDScript systems, scene tree); parallel iteration
/// is a typed-core feature and never touches Variant columns.
pub struct SendVariant(pub Variant);
// SAFETY: see contract above; values are only accessed on the main thread.
unsafe impl Send for SendVariant {}
unsafe impl Sync for SendVariant {}

struct SystemEntry {
    name: StringName,
    stage: StringName,
    priority: i64,
    seq: i64,
    callable: Callable,
}

#[derive(Default)]
struct Inner {
    core: CoreWorld,
    components: HashMap<StringName, ComponentId>,
    systems: Vec<SystemEntry>,
    system_seq: i64,
    resources: HashMap<StringName, Variant>,
    events: HashMap<StringName, Vec<Variant>>,
    events_prev: HashMap<StringName, Vec<Variant>>,
    commands: Vec<Command>,
    last_applied_spawns: Vec<i64>,
}

enum Command {
    Spawn(VarDictionary),
    Despawn(i64),
}

impl Inner {
    fn component(&mut self, name: &StringName) -> ComponentId {
        if let Some(&id) = self.components.get(name) {
            return id;
        }
        let id = self.core.register_dynamic::<SendVariant>();
        self.components.insert(name.clone(), id);
        id
    }
    fn spawn(&mut self, components: VarDictionary) -> i64 {
        let mut boxes = Vec::new();
        for (key, value) in components.iter_shared() {
            if let Ok(name) = key.try_to::<StringName>() {
                let id = self.component(&name);
                boxes.push((id, Box::new(SendVariant(value)) as Box<dyn std::any::Any + Send + Sync>));
            }
        }
        self.core.spawn_dynamic(boxes).to_handle()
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
                    self.core.despawn(Entity::from_handle(handle));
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
            inner: RefCell::new(Inner::default()),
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
        self.inner.borrow().core.is_alive(Entity::from_handle(handle))
    }

    #[func]
    pub(crate) fn despawn(&self, handle: i64) -> bool {
        self.inner
            .borrow_mut()
            .core
            .despawn(Entity::from_handle(handle))
    }

    #[func]
    pub(crate) fn entity_count(&self) -> i64 {
        self.inner.borrow().core.entity_count() as i64
    }

    #[func]
    pub(crate) fn archetype_count(&self) -> i64 {
        self.inner.borrow().core.archetype_count() as i64
    }

    #[func]
    pub(crate) fn set_component(&self, handle: i64, name: StringName, value: Variant) -> bool {
        let mut inner = self.inner.borrow_mut();
        let id = inner.component(&name);
        inner
            .core
            .insert_dynamic(Entity::from_handle(handle), id, Box::new(SendVariant(value)))
    }

    #[func]
    pub(crate) fn get_component(&self, handle: i64, name: StringName) -> Variant {
        let mut inner = self.inner.borrow_mut();
        let id = inner.component(&name);
        inner
            .core
            .get_dynamic::<SendVariant>(Entity::from_handle(handle), id)
            .map(|v| v.0.clone())
            .unwrap_or_else(Variant::nil)
    }

    #[func]
    pub(crate) fn has_component(&self, handle: i64, name: StringName) -> bool {
        let mut inner = self.inner.borrow_mut();
        let id = inner.component(&name);
        inner.core.has_dynamic(Entity::from_handle(handle), id)
    }

    #[func]
    pub(crate) fn remove_component(&self, handle: i64, name: StringName) -> bool {
        let mut inner = self.inner.borrow_mut();
        let id = inner.component(&name);
        inner.core.remove_dynamic(Entity::from_handle(handle), id)
    }

    /// Handles carrying every named component, sorted by entity id.
    #[func]
    pub(crate) fn query(&self, names: Array<Variant>) -> PackedInt64Array {
        let mut inner = self.inner.borrow_mut();
        let ids: Vec<ComponentId> = names
            .iter_shared()
            .filter_map(|v| v.try_to::<StringName>().ok())
            .map(|name| inner.component(&name))
            .collect();
        let mut result = PackedInt64Array::new();
        for entity in inner.core.query_dynamic(&ids) {
            result.push(entity.to_handle());
        }
        result
    }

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
            // Advance the core tick via an empty core schedule run.
            inner.core.run_schedule("__tick", 0.0);
            let mut entries: Vec<&SystemEntry> =
                inner.systems.iter().filter(|s| s.stage == stage).collect();
            entries.sort_by_key(|s| (s.priority, s.seq));
            entries.iter().map(|s| s.callable.clone()).collect()
        };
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

    #[func]
    pub(crate) fn current_tick(&self) -> i64 {
        self.inner.borrow().core.tick() as i64
    }

    #[func]
    pub(crate) fn changed_since(&self, name: StringName, since_tick: i64) -> PackedInt64Array {
        let mut inner = self.inner.borrow_mut();
        let id = inner.component(&name);
        let mut result = PackedInt64Array::new();
        for entity in inner.core.changed_since(id, since_tick.max(0) as u64) {
            result.push(entity.to_handle());
        }
        result
    }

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

    /// Native fast path over archetype chunks: position += velocity*delta
    /// for every entity carrying both Vector2 components, in Rust.
    #[func]
    pub(crate) fn step_movement(&self, delta: f64) {
        let mut inner = self.inner.borrow_mut();
        let pos_id = inner.component(&StringName::from("position"));
        let vel_id = inner.component(&StringName::from("velocity"));
        let handles: Vec<Entity> = inner.core.query_dynamic(&[pos_id, vel_id]);
        for entity in handles {
            let velocity = inner
                .core
                .get_dynamic::<SendVariant>(entity, vel_id)
                .and_then(|v| v.0.try_to::<Vector2>().ok());
            if let Some(velocity) = velocity {
                if let Some(pos) = inner.core.get_dynamic_mut::<SendVariant>(entity, pos_id) {
                    if let Ok(current) = pos.0.try_to::<Vector2>() {
                        pos.0 = (current + velocity * delta as f32).to_variant();
                    }
                }
            }
        }
    }
}
