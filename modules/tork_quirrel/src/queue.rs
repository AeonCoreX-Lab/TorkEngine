//! Bounded compile-request queue with per-module coalescing.
//!
//! Re-requesting a module that is already queued folds into the
//! pending entry (newest source hash and highest priority win)
//! instead of piling up stale compiles — the editor-save-storm
//! case, and the reason hot reload stays cheap.

use crate::error::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    Low,
    Normal,
    High,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompileRequest {
    pub module: String,
    pub priority: Priority,
    /// Content hash that triggered the request (hot-reload dedup).
    pub source_hash: u64,
    /// Whether the compiled bytecode may be cached to disk
    /// (manifest `bytecode_cache` capability).
    pub bytecode_cache: bool,
    seq: u64,
}

#[derive(Debug)]
pub struct CompileQueue {
    pending: Vec<CompileRequest>,
    capacity: usize,
    next_seq: u64,
}

impl CompileQueue {
    pub fn new(capacity: usize) -> Self {
        Self { pending: Vec::new(), capacity: capacity.max(1), next_seq: 0 }
    }
    pub fn len(&self) -> usize {
        self.pending.len()
    }
    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }
    pub fn contains(&self, module: &str) -> bool {
        self.pending.iter().any(|r| r.module == module)
    }

    /// Returns true if a new entry was queued, false if coalesced.
    pub fn enqueue(
        &mut self,
        module: &str,
        priority: Priority,
        source_hash: u64,
        bytecode_cache: bool,
    ) -> Result<bool> {
        if let Some(existing) = self.pending.iter_mut().find(|r| r.module == module) {
            existing.source_hash = source_hash;
            existing.bytecode_cache = bytecode_cache;
            existing.priority = existing.priority.max(priority);
            return Ok(false);
        }
        if self.pending.len() >= self.capacity {
            return Err(Error::QueueFull { capacity: self.capacity });
        }
        self.pending.push(CompileRequest {
            module: module.to_string(),
            priority,
            source_hash,
            bytecode_cache,
            seq: self.next_seq,
        });
        self.next_seq += 1;
        Ok(true)
    }

    /// Highest priority first; FIFO within a priority.
    pub fn pop(&mut self) -> Option<CompileRequest> {
        if self.pending.is_empty() {
            return None;
        }
        let mut best = 0;
        for i in 1..self.pending.len() {
            let (a, b) = (&self.pending[i], &self.pending[best]);
            if a.priority > b.priority || (a.priority == b.priority && a.seq < b.seq) {
                best = i;
            }
        }
        Some(self.pending.remove(best))
    }

    pub fn cancel(&mut self, module: &str) -> bool {
        let before = self.pending.len();
        self.pending.retain(|r| r.module != module);
        self.pending.len() != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coalesce_priority_capacity() {
        let mut q = CompileQueue::new(2);
        assert!(q.enqueue("ai", Priority::Low, 1, false).unwrap());
        assert!(!q.enqueue("ai", Priority::High, 2, true).unwrap()); // coalesced
        assert_eq!(q.len(), 1);
        q.enqueue("ui", Priority::Normal, 3, false).unwrap();
        assert!(matches!(
            q.enqueue("net", Priority::Normal, 4, false),
            Err(Error::QueueFull { .. })
        ));
        let first = q.pop().unwrap();
        assert_eq!(first.module, "ai"); // coalesced priority won
        assert_eq!(first.source_hash, 2);
        assert!(first.bytecode_cache);
        assert!(q.cancel("ui"));
        assert!(q.is_empty());
    }
}
