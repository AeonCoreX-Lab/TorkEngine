//! The global registry of named parameter collections.
//!
//! One `MaterialSystem` owns every collection (`"weather"`,
//! `"time_of_day"`, ...). It forwards per-frame updates to active
//! transitions and aggregates dirty events across collections for
//! polling listeners.

use crate::collection::{DirtyEvent, ParameterCollection};
use crate::error::{MaterialError, Result};
use crate::pack::PackedBuffer;
use std::collections::HashMap;

#[derive(Default)]
pub struct MaterialSystem {
    collections: Vec<ParameterCollection>,
    index: HashMap<String, usize>,
}

impl MaterialSystem {
    pub fn new() -> Self {
        Self::default()
    }

    /// Create an empty collection and return a mutable reference to
    /// define its parameters.
    pub fn create_collection(&mut self, name: &str) -> Result<&mut ParameterCollection> {
        if self.index.contains_key(name) {
            return Err(MaterialError::DuplicateCollection(name.to_string()));
        }
        self.index.insert(name.to_string(), self.collections.len());
        self.collections.push(ParameterCollection::new(name));
        Ok(self.collections.last_mut().unwrap())
    }

    pub fn collection(&self, name: &str) -> Result<&ParameterCollection> {
        self.index
            .get(name)
            .map(|&i| &self.collections[i])
            .ok_or_else(|| MaterialError::UnknownCollection(name.to_string()))
    }

    pub fn collection_mut(&mut self, name: &str) -> Result<&mut ParameterCollection> {
        let idx = *self
            .index
            .get(name)
            .ok_or_else(|| MaterialError::UnknownCollection(name.to_string()))?;
        Ok(&mut self.collections[idx])
    }

    pub fn collection_names(&self) -> Vec<&str> {
        self.collections.iter().map(|c| c.name()).collect()
    }

    /// Advance every collection's transition. Returns the names of
    /// collections whose transition finished this call.
    pub fn update(&mut self, dt_secs: f32) -> Vec<String> {
        let mut finished = Vec::new();
        for c in &mut self.collections {
            if c.update(dt_secs) {
                finished.push(c.name().to_string());
            }
        }
        finished
    }

    /// Drain dirty events from all collections (polling listeners).
    pub fn take_all_dirty(&mut self) -> Vec<DirtyEvent> {
        let mut events = Vec::new();
        for c in &mut self.collections {
            events.extend(c.take_dirty());
        }
        events
    }

    /// Pack one collection into its uniform block.
    pub fn pack_collection(&self, name: &str) -> Result<PackedBuffer> {
        Ok(self.collection(name)?.pack())
    }

    /// Sum of all collection generations — a cheap "did anything
    /// change anywhere" check. (Per-collection generations remain the
    /// precise signal for re-upload decisions.)
    pub fn total_generation(&self) -> u64 {
        self.collections.iter().map(|c| c.generation()).sum()
    }
}
