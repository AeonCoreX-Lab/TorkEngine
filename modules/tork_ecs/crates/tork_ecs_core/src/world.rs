//! World: entity/component registry, spawn/despawn, archetype moves,
//! resources, events, deferred commands, plugins, schedule execution.

use crate::schedule::{Schedule, SystemFn};
use crate::storage::*;
use std::any::{Any, TypeId};
use std::collections::HashMap;

pub trait Component: Send + Sync + 'static {}
impl<T: Send + Sync + 'static> Component for T {}

pub trait Plugin {
    fn name(&self) -> &'static str;
    fn build(&self, world: &mut World);
}

struct EventQueue<T> {
    current: Vec<T>,
    previous: Vec<T>,
}

pub struct World {
    pub(crate) archetypes: Vec<Archetype>,
    pub(crate) sparse: std::collections::HashMap<ComponentId, SparseColumn>,
    pub(crate) storage_kinds: std::collections::HashMap<ComponentId, StorageKind>,
    /// Query archetype cache: (a, b) -> (archetype count when cached, matches).
    pub(crate) query_cache: std::cell::RefCell<std::collections::HashMap<(ComponentId, ComponentId), (usize, Vec<usize>)>>,
    arch_index: HashMap<Vec<ComponentId>, usize>,
    locations: Vec<Option<Location>>,
    generations: Vec<u32>,
    free_ids: Vec<u32>,
    type_ids: HashMap<TypeId, ComponentId>,
    pub(crate) component_names: HashMap<ComponentId, String>,
    factories: HashMap<ComponentId, ColumnFactory>,
    next_component: ComponentId,
    resources: HashMap<TypeId, Box<dyn Any + Send + Sync>>,
    events: HashMap<TypeId, Box<dyn Any + Send + Sync>>,
    event_rotators: Vec<fn(&mut World)>,
    commands: Vec<Box<dyn FnOnce(&mut World) + Send>>,
    plugins: Vec<&'static str>,
    pub schedule: Schedule,
    pub hierarchy: crate::hierarchy::Hierarchy,
    tick: u64,
}

impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}

impl World {
    pub fn new() -> Self {
        Self {
            archetypes: Vec::new(),
            sparse: HashMap::new(),
            storage_kinds: HashMap::new(),
            query_cache: std::cell::RefCell::new(HashMap::new()),
            arch_index: HashMap::new(),
            locations: Vec::new(),
            generations: Vec::new(),
            free_ids: Vec::new(),
            type_ids: HashMap::new(),
            component_names: HashMap::new(),
            factories: HashMap::new(),
            next_component: 1,
            resources: HashMap::new(),
            events: HashMap::new(),
            event_rotators: Vec::new(),
            commands: Vec::new(),
            plugins: Vec::new(),
            schedule: Schedule::new(),
            hierarchy: crate::hierarchy::Hierarchy::new(),
            tick: 0,
        }
    }

    pub fn tick(&self) -> u64 {
        self.tick
    }

    // --- component registry ---
    pub fn register<T: Component>(&mut self) -> ComponentId {
        let type_id = TypeId::of::<T>();
        if let Some(&id) = self.type_ids.get(&type_id) {
            return id;
        }
        let id = self.next_component;
        self.next_component += 1;
        self.type_ids.insert(type_id, id);
        self.component_names
            .insert(id, std::any::type_name::<T>().to_string());
        self.factories.insert(id, column_factory::<T>());
        id
    }

    /// Register a dynamic (runtime-named) component type, e.g. Godot
    /// Variant columns in the binding crate.
    pub fn register_dynamic<T: Component>(&mut self) -> ComponentId {
        let id = self.next_component;
        self.next_component += 1;
        self.component_names
            .insert(id, std::any::type_name::<T>().to_string());
        self.factories.insert(id, column_factory::<T>());
        id
    }

    /// Name a component for snapshots/inspector (dynamic types).
    pub fn set_component_name(&mut self, id: ComponentId, name: &str) {
        self.component_names.insert(id, name.to_string());
    }

    pub fn component_name(&self, id: ComponentId) -> String {
        self.component_names
            .get(&id)
            .cloned()
            .unwrap_or_else(|| format!("component#{id}"))
    }

    pub fn component_id<T: Component>(&mut self) -> ComponentId {
        self.register::<T>()
    }

    fn archetype_for(&mut self, mut signature: Vec<ComponentId>) -> usize {
        signature.sort_unstable();
        signature.dedup();
        if let Some(&i) = self.arch_index.get(&signature) {
            return i;
        }
        let i = self.archetypes.len();
        self.archetypes.push(Archetype::new(signature.clone()));
        self.arch_index.insert(signature, i);
        i
    }

    // --- entity lifecycle ---
    fn alloc_entity(&mut self) -> Entity {
        if let Some(id) = self.free_ids.pop() {
            self.generations[id as usize] += 1;
            Entity {
                id,
                generation: self.generations[id as usize],
            }
        } else {
            let id = self.generations.len() as u32;
            self.generations.push(1);
            self.locations.push(None);
            Entity { id, generation: 1 }
        }
    }

    pub fn is_alive(&self, entity: Entity) -> bool {
        self.generations
            .get(entity.id as usize)
            .map(|&g| g == entity.generation)
            .unwrap_or(false)
            && self
                .locations
                .get(entity.id as usize)
                .map(|l| l.is_some())
                .unwrap_or(false)
    }

    /// Register a sparse-set component (Bevy-style): add/remove never
    /// moves the entity between archetypes.
    pub fn register_sparse<T: Send + Sync + 'static>(&mut self) -> ComponentId {
        let id = self.register::<T>();
        self.storage_kinds.insert(id, StorageKind::Sparse);
        self.sparse.entry(id).or_insert_with(SparseColumn::new);
        id
    }

    pub fn insert_sparse<T: Send + Sync + 'static>(&mut self, entity: Entity, value: T) -> bool {
        if !self.is_alive(entity) { return false; }
        let id = self.register_sparse::<T>();
        let tick = self.tick;
        self.sparse.get_mut(&id).unwrap().insert(entity, Box::new(value), tick);
        true
    }

    pub fn get_sparse<T: 'static>(&self, entity: Entity) -> Option<&T> {
        let id = *self.type_ids.get(&std::any::TypeId::of::<T>())?;
        self.sparse.get(&id)?.get(entity)?.1.downcast_ref::<T>()
    }

    pub fn remove_sparse<T: 'static>(&mut self, entity: Entity) -> Option<T> {
        let id = *self.type_ids.get(&std::any::TypeId::of::<T>())?;
        let boxed = self.sparse.get_mut(&id)?.remove(entity)?;
        boxed.downcast::<T>().ok().map(|b| *b)
    }

    pub fn has_sparse<T: 'static>(&self, entity: Entity) -> bool {
        self.get_sparse::<T>(entity).is_some()
    }

    pub fn entity_count(&self) -> usize {
        self.archetypes.iter().map(|a| a.entity_count()).sum()
    }

    pub fn archetype_count(&self) -> usize {
        self.archetypes.len()
    }

    /// Spawn from dynamic component boxes (binding crate path).
    pub fn spawn_dynamic(
        &mut self,
        components: Vec<(ComponentId, Box<dyn Any + Send + Sync>)>,
    ) -> Entity {
        let signature: Vec<ComponentId> = components.iter().map(|(id, _)| *id).collect();
        let arch = self.archetype_for(signature);
        let entity = self.alloc_entity();
        let tick = self.tick;
        let factories = &self.factories;
        let archetype = &mut self.archetypes[arch];
        let chunk_i = archetype.writable_chunk(factories);
        let chunk = &mut archetype.chunks[chunk_i];
        let row = chunk.entities.len();
        chunk.entities.push(entity);
        for (id, value) in components {
            chunk
                .columns
                .get_mut(&id)
                .expect("tork_ecs: column missing in archetype")
                .push_box(value, tick);
        }
        self.locations[entity.id as usize] = Some(Location {
            archetype: arch,
            chunk: chunk_i,
            row,
        });
        entity
    }

    /// Remove a row, returning its component boxes; fixes the location
    /// of the entity swapped into the hole.
    fn extract_row(
        &mut self,
        loc: Location,
    ) -> Vec<(ComponentId, Box<dyn Any + Send + Sync>)> {
        let archetype = &mut self.archetypes[loc.archetype];
        let signature = archetype.signature.clone();
        let chunk = &mut archetype.chunks[loc.chunk];
        let removed = chunk.entities.swap_remove(loc.row);
        debug_assert_eq!(removed.id, {
            let _ = removed;
            removed.id
        });
        if loc.row < chunk.entities.len() {
            let moved = chunk.entities[loc.row];
            self.locations[moved.id as usize] = Some(loc);
        }
        signature
            .into_iter()
            .map(|id| {
                let value = chunk
                    .columns
                    .get_mut(&id)
                    .expect("tork_ecs: column missing")
                    .swap_remove_box(loc.row);
                (id, value)
            })
            .collect()
    }

    pub fn despawn(&mut self, entity: Entity) -> bool {
        if !self.is_alive(entity) {
            return false;
        }
        let loc = self.locations[entity.id as usize].take().unwrap();
        for column in self.sparse.values_mut() {
            column.remove(entity);
        }
        self.extract_row(loc);
        self.free_ids.push(entity.id);
        true
    }

    /// Insert or replace a component, moving the entity to the matching
    /// archetype when its component set changes.
    pub fn insert_dynamic(
        &mut self,
        entity: Entity,
        component: ComponentId,
        value: Box<dyn Any + Send + Sync>,
    ) -> bool {
        if !self.is_alive(entity) {
            return false;
        }
        let loc = self.locations[entity.id as usize].unwrap();
        if self.archetypes[loc.archetype].has(component) {
            let tick = self.tick;
            self.archetypes[loc.archetype].chunks[loc.chunk]
                .columns
                .get_mut(&component)
                .unwrap()
                .set_box(loc.row, value, tick);
            return true;
        }
        let mut boxes = self.extract_row(loc);
        boxes.push((component, value));
        self.place(entity, boxes);
        true
    }

    pub fn remove_dynamic(&mut self, entity: Entity, component: ComponentId) -> bool {
        if !self.is_alive(entity) {
            return false;
        }
        let loc = self.locations[entity.id as usize].unwrap();
        if !self.archetypes[loc.archetype].has(component) {
            return false;
        }
        let boxes: Vec<_> = self
            .extract_row(loc)
            .into_iter()
            .filter(|(id, _)| *id != component)
            .collect();
        self.place(entity, boxes);
        true
    }

    fn place(
        &mut self,
        entity: Entity,
        components: Vec<(ComponentId, Box<dyn Any + Send + Sync>)>,
    ) {
        let signature: Vec<ComponentId> = components.iter().map(|(id, _)| *id).collect();
        let arch = self.archetype_for(signature);
        let tick = self.tick;
        let factories = &self.factories;
        let archetype = &mut self.archetypes[arch];
        let chunk_i = archetype.writable_chunk(factories);
        let chunk = &mut archetype.chunks[chunk_i];
        let row = chunk.entities.len();
        chunk.entities.push(entity);
        for (id, value) in components {
            chunk.columns.get_mut(&id).unwrap().push_box(value, tick);
        }
        self.locations[entity.id as usize] = Some(Location {
            archetype: arch,
            chunk: chunk_i,
            row,
        });
    }

    pub fn has_dynamic(&self, entity: Entity, component: ComponentId) -> bool {
        if !self.is_alive(entity) {
            return false;
        }
        let loc = self.locations[entity.id as usize].unwrap();
        self.archetypes[loc.archetype].has(component)
    }

    pub fn get_dynamic<T: 'static>(
        &self,
        entity: Entity,
        component: ComponentId,
    ) -> Option<&T> {
        if !self.is_alive(entity) {
            return None;
        }
        let loc = self.locations[entity.id as usize].unwrap();
        self.archetypes[loc.archetype].chunks[loc.chunk]
            .column::<T>(component)
            .map(|c| &c.values[loc.row])
    }

    pub fn get_dynamic_mut<T: 'static>(
        &mut self,
        entity: Entity,
        component: ComponentId,
    ) -> Option<&mut T> {
        if !self.is_alive(entity) {
            return None;
        }
        let loc = self.locations[entity.id as usize].unwrap();
        let tick = self.tick;
        self.archetypes[loc.archetype].chunks[loc.chunk]
            .column_mut::<T>(component)
            .map(|c| {
                c.changed[loc.row] = tick;
                &mut c.values[loc.row]
            })
    }

    /// Handles carrying every listed component, sorted by entity id.
    pub fn query_dynamic(&self, components: &[ComponentId]) -> Vec<Entity> {
        let mut out = Vec::new();
        for archetype in &self.archetypes {
            if components.iter().all(|id| archetype.has(*id)) {
                for chunk in &archetype.chunks {
                    out.extend_from_slice(&chunk.entities);
                }
            }
        }
        out.sort_unstable();
        out
    }

    /// Entities whose component changed after `since_tick`.
    pub fn changed_since(&self, component: ComponentId, since_tick: u64) -> Vec<Entity> {
        let mut out = Vec::new();
        for archetype in &self.archetypes {
            if !archetype.has(component) {
                continue;
            }
            for chunk in &archetype.chunks {
                if let Some(column) = chunk.columns.get(&component) {
                    for (row, &t) in column.changed_ticks().iter().enumerate() {
                        if t > since_tick {
                            out.push(chunk.entities[row]);
                        }
                    }
                }
            }
        }
        out.sort_unstable();
        out
    }

    // --- typed convenience ---
    pub fn spawn<T: Component>(&mut self, value: T) -> Entity {
        let id = self.register::<T>();
        self.spawn_dynamic(vec![(id, Box::new(value))])
    }

    pub fn insert<T: Component>(&mut self, entity: Entity, value: T) -> bool {
        let id = self.register::<T>();
        self.insert_dynamic(entity, id, Box::new(value))
    }

    pub fn remove<T: Component>(&mut self, entity: Entity) -> bool {
        let id = self.register::<T>();
        self.remove_dynamic(entity, id)
    }

    pub fn get<T: Component>(&mut self, entity: Entity) -> Option<&T> {
        let id = self.register::<T>();
        self.get_dynamic(entity, id)
    }

    pub fn get_mut<T: Component>(&mut self, entity: Entity) -> Option<&mut T> {
        let id = self.register::<T>();
        self.get_dynamic_mut(entity, id)
    }

    // --- resources ---
    pub fn insert_resource<T: Component>(&mut self, value: T) {
        self.resources.insert(TypeId::of::<T>(), Box::new(value));
    }
    pub fn resource<T: Component>(&self) -> Option<&T> {
        self.resources
            .get(&TypeId::of::<T>())
            .and_then(|b| b.downcast_ref())
    }
    pub fn resource_mut<T: Component>(&mut self) -> Option<&mut T> {
        self.resources
            .get_mut(&TypeId::of::<T>())
            .and_then(|b| b.downcast_mut())
    }
    pub fn has_resource<T: Component>(&self) -> bool {
        self.resources.contains_key(&TypeId::of::<T>())
    }

    // --- events (double-buffered, Bevy-style) ---
    pub fn send_event<T: Component>(&mut self, event: T) {
        let type_id = TypeId::of::<T>();
        if !self.events.contains_key(&type_id) {
            self.events.insert(
                type_id,
                Box::new(EventQueue::<T> {
                    current: Vec::new(),
                    previous: Vec::new(),
                }),
            );
            self.event_rotators.push(|world: &mut World| {
                if let Some(queue) = world
                    .events
                    .get_mut(&TypeId::of::<T>())
                    .and_then(|b| b.downcast_mut::<EventQueue<T>>())
                {
                    queue.previous = std::mem::take(&mut queue.current);
                }
            });
        }
        self.events
            .get_mut(&type_id)
            .unwrap()
            .downcast_mut::<EventQueue<T>>()
            .unwrap()
            .current
            .push(event);
    }

    pub fn read_events<T: Component + Clone>(&self) -> Vec<T> {
        match self
            .events
            .get(&TypeId::of::<T>())
            .and_then(|b| b.downcast_ref::<EventQueue<T>>())
        {
            Some(queue) => queue
                .previous
                .iter()
                .chain(queue.current.iter())
                .cloned()
                .collect(),
            None => Vec::new(),
        }
    }

    fn rotate_events(&mut self) {
        let rotators = self.event_rotators.clone();
        for rotate in rotators {
            rotate(self);
        }
    }

    // --- deferred commands ---
    pub fn queue_command(&mut self, command: impl FnOnce(&mut World) + Send + 'static) {
        self.commands.push(Box::new(command));
    }
    pub fn queue_spawn<T: Component>(&mut self, value: T) {
        self.queue_command(move |world| {
            world.spawn(value);
        });
    }
    pub fn queue_despawn(&mut self, entity: Entity) {
        self.queue_command(move |world| {
            world.despawn(entity);
        });
    }
    pub fn apply_commands(&mut self) {
        for command in std::mem::take(&mut self.commands) {
            command(self);
        }
    }

    // --- plugins & schedule ---
    pub fn add_plugin(&mut self, plugin: &dyn Plugin) -> bool {
        if self.plugins.contains(&plugin.name()) {
            return false;
        }
        self.plugins.push(plugin.name());
        plugin.build(self);
        true
    }

    pub fn add_system(
        &mut self,
        name: &'static str,
        stage: &'static str,
        priority: i32,
        system: impl FnMut(&mut World, f32) + Send + 'static,
    ) {
        self.schedule.add(name, stage, priority, system);
    }

    /// Run one schedule stage: tick advances, systems run in
    /// (priority, registration) order, deferred commands apply, and
    /// events rotate (readable until end of the next run).
    pub fn run_schedule(&mut self, stage: &str, delta: f32) {
        self.tick += 1;
        let mut schedule = std::mem::take(&mut self.schedule);
        let mut systems: Vec<(usize, SystemFn)> = schedule.take_stage_where(stage, self);
        self.schedule = schedule;
        for (_, system) in systems.iter_mut() {
            system(self, delta);
        }
        self.schedule.return_systems(systems);
        self.apply_commands();
        self.rotate_events();
    }
}
