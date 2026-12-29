//! Typed queries over archetype chunks, including parallel iteration
//! (rayon over chunks, Bevy `par_iter` style) and change filters.

use crate::storage::*;
use crate::world::{Component, World};
use rayon::prelude::*;

impl World {
    pub fn query_entities<A: Component, B: Component>(&mut self) -> Vec<Entity> {
        let a = self.register::<A>();
        let b = self.register::<B>();
        self.query_dynamic(&[a, b])
    }

    pub fn for_each<A: Component, B: Component>(
        &mut self,
        mut f: impl FnMut(Entity, &A, &B),
    ) {
        let a_id = self.register::<A>();
        let b_id = self.register::<B>();
        for archetype in &self.archetypes {
            if !archetype.has(a_id) || !archetype.has(b_id) {
                continue;
            }
            for chunk in &archetype.chunks {
                let a_col = chunk.column::<A>(a_id).unwrap();
                let b_col = chunk.column::<B>(b_id).unwrap();
                for (row, entity) in chunk.entities.iter().enumerate() {
                    f(*entity, &a_col.values[row], &b_col.values[row]);
                }
            }
        }
    }

    pub fn for_each_mut<A: Component, B: Component>(
        &mut self,
        mut f: impl FnMut(Entity, &mut A, &B),
    ) {
        let a_id = self.register::<A>();
        let b_id = self.register::<B>();
        let tick = self.tick();
        for archetype in &mut self.archetypes {
            if !archetype.has(a_id) || !archetype.has(b_id) {
                continue;
            }
            for chunk in &mut archetype.chunks {
                // Split the two columns: distinct component ids, so the
                // raw pointers never alias.
                let a_ptr = chunk.column_mut::<A>(a_id).unwrap() as *mut TypedColumn<A>;
                let b_ptr = chunk.column::<B>(b_id).unwrap() as *const TypedColumn<B>;
                let entities = chunk.entities.clone();
                // SAFETY: a_id != b_id (distinct types), columns are
                // separate allocations; no other reference is live here.
                unsafe {
                    let a_col = &mut *a_ptr;
                    let b_col = &*b_ptr;
                    for (row, entity) in entities.iter().enumerate() {
                        f(*entity, &mut a_col.values[row], &b_col.values[row]);
                        a_col.changed[row] = tick;
                    }
                }
            }
        }
    }

    /// Parallel mutable iteration: chunks are processed across threads.
    /// The closure must only touch the row it is given.
    pub fn par_for_each_mut<A: Component, B: Component>(
        &mut self,
        f: impl Fn(Entity, &mut A, &B) + Send + Sync,
    ) {
        let a_id = self.register::<A>();
        let b_id = self.register::<B>();
        let tick = self.tick();
        let mut chunks: Vec<&mut Chunk> = Vec::new();
        for archetype in &mut self.archetypes {
            if archetype.has(a_id) && archetype.has(b_id) {
                chunks.extend(archetype.chunks.iter_mut());
            }
        }
        chunks.par_iter_mut().for_each(|chunk| {
            let a_ptr = chunk.column_mut::<A>(a_id).unwrap() as *mut TypedColumn<A>;
            let b_ptr = chunk.column::<B>(b_id).unwrap() as *const TypedColumn<B>;
            let entities = chunk.entities.clone();
            // SAFETY: distinct columns; each chunk is exclusively owned
            // by one rayon task.
            unsafe {
                let a_col = &mut *a_ptr;
                let b_col = &*b_ptr;
                for (row, entity) in entities.iter().enumerate() {
                    f(*entity, &mut a_col.values[row], &b_col.values[row]);
                    a_col.changed[row] = tick;
                }
            }
        });
    }

    /// Visit every entity carrying `A`, in archetype/chunk/row
    /// order, with the row's changed tick. This is the column-scan
    /// path GPU mirrors (`tork_vram`) sync from: contiguous columns,
    /// no per-entity location lookup, no sorting or allocation.
    /// Order is deterministic for a given spawn/despawn history but
    /// is *not* sorted by entity id.
    pub fn visit_component<A: Component>(
        &mut self,
        mut f: impl FnMut(Entity, &A, u64),
    ) {
        let a_id = self.register::<A>();
        for archetype in &self.archetypes {
            if !archetype.has(a_id) {
                continue;
            }
            for chunk in &archetype.chunks {
                let col = chunk.column::<A>(a_id).unwrap();
                for (row, entity) in chunk.entities.iter().enumerate() {
                    f(*entity, &col.values[row], col.changed[row]);
                }
            }
        }
    }

    /// Number of entities carrying `A` (column lengths summed).
    pub fn component_count<A: Component>(&mut self) -> usize {
        let a_id = self.register::<A>();
        self.archetypes
            .iter()
            .filter(|arch| arch.has(a_id))
            .flat_map(|arch| arch.chunks.iter())
            .map(|chunk| chunk.entities.len())
            .sum()
    }

    /// Iterate entities whose `A` changed after `since_tick`.
    pub fn for_each_changed<A: Component>(
        &mut self,
        since_tick: u64,
        mut f: impl FnMut(Entity, &A),
    ) {
        let a_id = self.register::<A>();
        for archetype in &self.archetypes {
            if !archetype.has(a_id) {
                continue;
            }
            for chunk in &archetype.chunks {
                let col = chunk.column::<A>(a_id).unwrap();
                for (row, entity) in chunk.entities.iter().enumerate() {
                    if col.changed[row] > since_tick {
                        f(*entity, &col.values[row]);
                    }
                }
            }
        }
    }
}


impl World {
    /// Archetypes matching both components, cached until a new
    /// archetype appears (Bevy-style query state caching).
    pub(crate) fn matched_archetypes(&self, a: crate::storage::ComponentId, b: crate::storage::ComponentId) -> Vec<usize> {
        let count = self.archetypes.len();
        if let Some((cached_count, matches)) = self.query_cache.borrow().get(&(a, b)) {
            if *cached_count == count {
                return matches.clone();
            }
        }
        let matches: Vec<usize> = self.archetypes.iter().enumerate()
            .filter(|(_, arch)| arch.signature.contains(&a) && arch.signature.contains(&b))
            .map(|(i, _)| i).collect();
        self.query_cache.borrow_mut().insert((a, b), (count, matches.clone()));
        matches
    }
}
