//! In-memory PSO cache with hit/miss statistics and optional LRU
//! capacity. The cache stores descriptors and opaque handles; creating
//! the actual GPU pipeline is the caller's compile callback.

use crate::descriptor::{PsoDescriptor, PsoKey};
use crate::error::Result;
use std::collections::HashMap;

/// Opaque handle to a compiled pipeline, assigned by the cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PsoHandle(pub u64);

/// Counters describing cache behaviour since creation (or last reset).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CacheStats {
    pub hits: u64,
    pub misses: u64,
    pub inserts: u64,
    pub evictions: u64,
    /// Lookups whose key matched but whose descriptor differed — a hash
    /// collision, treated as a miss.
    pub collisions: u64,
    /// Entries seeded from a disk manifest without compiling.
    pub manifest_seeded: u64,
}

impl CacheStats {
    pub fn lookups(&self) -> u64 {
        self.hits + self.misses
    }
    /// Hit ratio in `0.0..=1.0`; `0.0` before any lookup.
    pub fn hit_ratio(&self) -> f64 {
        if self.lookups() == 0 {
            0.0
        } else {
            self.hits as f64 / self.lookups() as f64
        }
    }
}

struct Entry {
    descriptor: PsoDescriptor,
    handle: PsoHandle,
    last_used: u64,
    /// True when seeded from a manifest: known to the driver cache but
    /// not yet materialised this run.
    from_manifest: bool,
}

/// The PSO cache. Single-threaded by design (`&mut self` everywhere);
/// wrap in a mutex or shard per render thread if needed.
pub struct PsoCache {
    entries: HashMap<PsoKey, Entry>,
    capacity: Option<usize>,
    next_handle: u64,
    tick: u64,
    stats: CacheStats,
}

impl Default for PsoCache {
    fn default() -> Self {
        Self::new()
    }
}

impl PsoCache {
    /// Unbounded cache.
    pub fn new() -> Self {
        Self::with_capacity(None)
    }

    /// Cache holding at most `capacity` entries; inserting beyond that
    /// evicts the least-recently-used entry. `None` means unbounded,
    /// `Some(0)` is treated as unbounded (a zero-entry cache is a bug,
    /// not a configuration).
    pub fn with_capacity(capacity: Option<usize>) -> Self {
        Self {
            entries: HashMap::new(),
            capacity: capacity.filter(|&c| c > 0),
            next_handle: 1,
            tick: 0,
            stats: CacheStats::default(),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    pub fn stats(&self) -> CacheStats {
        self.stats
    }
    pub fn reset_stats(&mut self) {
        self.stats = CacheStats::default();
    }
    pub fn contains(&self, desc: &PsoDescriptor) -> bool {
        self.entries
            .get(&desc.key())
            .map(|e| same_pipeline(&e.descriptor, desc))
            .unwrap_or(false)
    }
    /// All cached descriptors (for manifest export), sorted by key so
    /// manifest bytes are deterministic.
    pub fn descriptors_sorted(&self) -> Vec<PsoDescriptor> {
        let mut keys: Vec<PsoKey> = self.entries.keys().copied().collect();
        keys.sort_unstable();
        keys.into_iter()
            .map(|k| self.entries[&k].descriptor.clone())
            .collect()
    }

    /// Look up a descriptor. Records a hit or a miss.
    pub fn get(&mut self, desc: &PsoDescriptor) -> Option<PsoHandle> {
        self.tick += 1;
        let key = desc.key();
        match self.entries.get_mut(&key) {
            Some(entry) if same_pipeline(&entry.descriptor, desc) => {
                entry.last_used = self.tick;
                self.stats.hits += 1;
                Some(entry.handle)
            }
            Some(_) => {
                self.stats.collisions += 1;
                self.stats.misses += 1;
                None
            }
            None => {
                self.stats.misses += 1;
                None
            }
        }
    }

    /// Insert a descriptor assumed already compiled (or seeded).
    /// Returns the handle; re-inserting the same pipeline returns the
    /// existing handle without counting a new insert.
    pub fn insert(&mut self, desc: PsoDescriptor) -> Result<PsoHandle> {
        self.insert_inner(desc, false)
    }

    pub(crate) fn insert_seeded(&mut self, desc: PsoDescriptor) -> Result<PsoHandle> {
        self.insert_inner(desc, true)
    }

    fn insert_inner(&mut self, desc: PsoDescriptor, seeded: bool) -> Result<PsoHandle> {
        desc.validate()?;
        self.tick += 1;
        let key = desc.key();
        if let Some(entry) = self.entries.get_mut(&key) {
            if same_pipeline(&entry.descriptor, &desc) {
                entry.last_used = self.tick;
                return Ok(entry.handle);
            }
            self.stats.collisions += 1;
            // Collision: replace. The evicted pipeline will simply miss
            // and recompile next time it is requested.
            self.stats.evictions += 1;
        }
        if let Some(cap) = self.capacity {
            while self.entries.len() >= cap {
                self.evict_lru();
            }
        }
        let handle = PsoHandle(self.next_handle);
        self.next_handle += 1;
        self.entries.insert(
            key,
            Entry { descriptor: desc, handle, last_used: self.tick, from_manifest: seeded },
        );
        self.stats.inserts += 1;
        if seeded {
            self.stats.manifest_seeded += 1;
        }
        Ok(handle)
    }

    /// The main entry point: return the cached handle, or call `compile`
    /// exactly once on a miss and cache its result. `compile` receives
    /// the descriptor and is where the caller creates the real GPU
    /// pipeline; its error propagates and nothing is cached.
    pub fn get_or_compile<E>(
        &mut self,
        desc: &PsoDescriptor,
        compile: impl FnOnce(&PsoDescriptor) -> std::result::Result<(), E>,
    ) -> std::result::Result<PsoHandle, CompileError<E>> {
        desc.validate().map_err(CompileError::Invalid)?;
        if let Some(handle) = self.get(desc) {
            return Ok(handle);
        }
        compile(desc).map_err(CompileError::Compile)?;
        self.insert(desc.clone()).map_err(CompileError::Invalid)
    }

    /// Whether the entry for `desc` was seeded from a manifest and has
    /// not been materialised yet this run. Materialisation itself is
    /// the caller's driver call; use [`Self::mark_materialised`] after.
    pub fn is_manifest_seeded(&self, desc: &PsoDescriptor) -> bool {
        self.entries
            .get(&desc.key())
            .map(|e| e.from_manifest && same_pipeline(&e.descriptor, desc))
            .unwrap_or(false)
    }

    pub fn mark_materialised(&mut self, desc: &PsoDescriptor) {
        if let Some(entry) = self.entries.get_mut(&desc.key()) {
            if same_pipeline(&entry.descriptor, desc) {
                entry.from_manifest = false;
            }
        }
    }

    /// Drop every entry (e.g. after a device loss). Stats are kept;
    /// handles issued before the clear must be considered dead.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    fn evict_lru(&mut self) {
        if let Some((&key, _)) = self.entries.iter().min_by_key(|(_, e)| e.last_used) {
            self.entries.remove(&key);
            self.stats.evictions += 1;
        }
    }
}

/// Error from [`PsoCache::get_or_compile`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompileError<E> {
    Invalid(crate::error::PsoError),
    Compile(E),
}

impl<E: std::fmt::Display> std::fmt::Display for CompileError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CompileError::Invalid(e) => write!(f, "{e}"),
            CompileError::Compile(e) => write!(f, "pipeline compile failed: {e}"),
        }
    }
}
impl<E: std::fmt::Debug + std::fmt::Display> std::error::Error for CompileError<E> {}

/// Pipeline identity ignores the debug label.
pub(crate) fn same_pipeline(a: &PsoDescriptor, b: &PsoDescriptor) -> bool {
    a.canonical_bytes() == b.canonical_bytes()
}
