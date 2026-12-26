//! Archetype/chunk storage (Bevy-style, own implementation).
//!
//! Entities sharing the same component set live in one archetype.
//! Each archetype holds chunks of up to [`CHUNK_CAPACITY`] rows; a chunk
//! stores one dense column per component type, so iteration touches
//! contiguous memory and only the components a query asks for.

use std::any::Any;
use std::collections::HashMap;

pub const CHUNK_CAPACITY: usize = 1024;

/// Generational entity handle. A stale handle (despawned, id reused)
/// never resolves to the new entity.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct Entity {
    pub id: u32,
    pub generation: u32,
}

impl Entity {
    pub fn to_handle(self) -> i64 {
        ((self.generation as i64) << 32) | self.id as i64
    }
    pub fn from_handle(handle: i64) -> Self {
        Self {
            id: (handle & 0xFFFF_FFFF) as u32,
            generation: (handle >> 32) as u32,
        }
    }
}

pub type ComponentId = u64;
pub type ColumnFactory = fn() -> Box<dyn Column>;

/// Type-erased dense column. Values move between archetypes as boxes;
/// typed access downcasts to [`TypedColumn<T>`].
pub trait Column: Send + Sync {
    fn len(&self) -> usize;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    fn swap_remove_box(&mut self, row: usize) -> Box<dyn Any + Send + Sync>;
    fn push_box(&mut self, value: Box<dyn Any + Send + Sync>, tick: u64);
    fn set_box(&mut self, row: usize, value: Box<dyn Any + Send + Sync>, tick: u64);
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
    fn changed_ticks(&self) -> &[u64];
    fn added_ticks(&self) -> &[u64];
}

pub struct TypedColumn<T> {
    pub values: Vec<T>,
    pub changed: Vec<u64>,
    pub added: Vec<u64>,
}

impl<T> Default for TypedColumn<T> {
    fn default() -> Self {
        Self {
            values: Vec::new(),
            changed: Vec::new(),
            added: Vec::new(),
        }
    }
}

impl<T: Send + Sync + 'static> Column for TypedColumn<T> {
    fn len(&self) -> usize {
        self.values.len()
    }
    fn swap_remove_box(&mut self, row: usize) -> Box<dyn Any + Send + Sync> {
        self.changed.swap_remove(row);
        self.added.swap_remove(row);
        Box::new(self.values.swap_remove(row))
    }
    fn push_box(&mut self, value: Box<dyn Any + Send + Sync>, tick: u64) {
        let value = *value
            .downcast::<T>()
            .expect("tork_ecs: component type mismatch on push");
        self.values.push(value);
        self.changed.push(tick);
        self.added.push(tick);
    }
    fn set_box(&mut self, row: usize, value: Box<dyn Any + Send + Sync>, tick: u64) {
        let value = *value
            .downcast::<T>()
            .expect("tork_ecs: component type mismatch on set");
        self.values[row] = value;
        self.changed[row] = tick;
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    fn changed_ticks(&self) -> &[u64] {
        &self.changed
    }
    fn added_ticks(&self) -> &[u64] {
        &self.added
    }
}

pub fn column_factory<T: Send + Sync + 'static>() -> ColumnFactory {
    || Box::new(TypedColumn::<T>::default())
}

pub struct Chunk {
    pub entities: Vec<Entity>,
    pub columns: HashMap<ComponentId, Box<dyn Column>>,
}

impl Chunk {
    pub fn new(signature: &[ComponentId], factories: &HashMap<ComponentId, ColumnFactory>) -> Self {
        let mut columns = HashMap::new();
        for &id in signature {
            let factory = factories
                .get(&id)
                .expect("tork_ecs: unregistered component in archetype");
            columns.insert(id, factory());
        }
        Self {
            entities: Vec::new(),
            columns,
        }
    }
    pub fn is_full(&self) -> bool {
        self.entities.len() >= CHUNK_CAPACITY
    }
    pub fn column<T: 'static>(&self, id: ComponentId) -> Option<&TypedColumn<T>> {
        self.columns.get(&id)?.as_any().downcast_ref()
    }
    pub fn column_mut<T: 'static>(&mut self, id: ComponentId) -> Option<&mut TypedColumn<T>> {
        self.columns.get_mut(&id)?.as_any_mut().downcast_mut()
    }
}

pub struct Archetype {
    /// Sorted component ids; the archetype identity.
    pub signature: Vec<ComponentId>,
    pub chunks: Vec<Chunk>,
}

impl Archetype {
    pub fn new(signature: Vec<ComponentId>) -> Self {
        Self {
            signature,
            chunks: Vec::new(),
        }
    }
    pub fn entity_count(&self) -> usize {
        self.chunks.iter().map(|c| c.entities.len()).sum()
    }
    pub fn has(&self, id: ComponentId) -> bool {
        self.signature.binary_search(&id).is_ok()
    }
    /// Index of a chunk with room, creating one if needed.
    pub fn writable_chunk(
        &mut self,
        factories: &HashMap<ComponentId, ColumnFactory>,
    ) -> usize {
        if let Some(i) = self.chunks.iter().position(|c| !c.is_full()) {
            return i;
        }
        self.chunks.push(Chunk::new(&self.signature, factories));
        self.chunks.len() - 1
    }
}

#[derive(Clone, Copy)]
pub struct Location {
    pub archetype: usize,
    pub chunk: usize,
    pub row: usize,
}

/// Storage kind per component, after Bevy's table vs sparse-set split:
/// table components live in archetype chunks (fast iteration, moves on
/// add/remove); sparse components live in a sparse set keyed by entity
/// (add/remove never moves the entity — for frequently toggled data
/// such as status effects).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StorageKind {
    Table,
    Sparse,
}

/// Sparse-set column: dense values + entity index. Swap-remove keeps
/// the dense array packed.
pub struct SparseColumn {
    pub dense: Vec<(Entity, Box<dyn std::any::Any + Send + Sync>, u64, u64)>,
    pub index: std::collections::HashMap<Entity, usize>,
}

impl SparseColumn {
    pub fn new() -> Self {
        Self { dense: Vec::new(), index: std::collections::HashMap::new() }
    }
    pub fn insert(&mut self, entity: Entity, value: Box<dyn std::any::Any + Send + Sync>, tick: u64) {
        if let Some(&i) = self.index.get(&entity) {
            self.dense[i].1 = value;
            self.dense[i].3 = tick;
        } else {
            self.index.insert(entity, self.dense.len());
            self.dense.push((entity, value, tick, tick));
        }
    }
    pub fn remove(&mut self, entity: Entity) -> Option<Box<dyn std::any::Any + Send + Sync>> {
        let i = self.index.remove(&entity)?;
        let (_, value, _, _) = self.dense.swap_remove(i);
        if i < self.dense.len() {
            let moved = self.dense[i].0;
            self.index.insert(moved, i);
        }
        Some(value)
    }
    pub fn get(&self, entity: Entity) -> Option<&(Entity, Box<dyn std::any::Any + Send + Sync>, u64, u64)> {
        self.index.get(&entity).map(|&i| &self.dense[i])
    }
}
