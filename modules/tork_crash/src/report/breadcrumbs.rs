//! Breadcrumb ring buffer: the last N events before a crash.

use std::collections::VecDeque;
use std::time::{SystemTime, UNIX_EPOCH};

/// One breadcrumb: something that happened before the crash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Breadcrumb {
    pub timestamp_unix_ms: u64,
    /// Category such as "ui", "net", "scene", "input".
    pub category: String,
    pub message: String,
    /// "info", "warning", "error" — free-form, caller-chosen.
    pub level: String,
}

impl Breadcrumb {
    pub fn new(category: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            timestamp_unix_ms: now_unix_ms(),
            category: category.into(),
            message: message.into(),
            level: "info".to_string(),
        }
    }
    pub fn at(timestamp_unix_ms: u64, category: impl Into<String>, message: impl Into<String>) -> Self {
        Self { timestamp_unix_ms, category: category.into(), message: message.into(), level: "info".into() }
    }
    pub fn with_level(mut self, level: impl Into<String>) -> Self {
        self.level = level.into();
        self
    }
}

pub fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Fixed-capacity ring buffer. When full, the oldest breadcrumb is
/// evicted. Capacity 0 disables recording.
#[derive(Clone, Debug)]
pub struct BreadcrumbRing {
    capacity: usize,
    items: VecDeque<Breadcrumb>,
}

impl BreadcrumbRing {
    pub fn new(capacity: usize) -> Self {
        Self { capacity, items: VecDeque::with_capacity(capacity.min(1024)) }
    }
    pub fn capacity(&self) -> usize {
        self.capacity
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    pub fn push(&mut self, crumb: Breadcrumb) {
        if self.capacity == 0 {
            return;
        }
        while self.items.len() >= self.capacity {
            self.items.pop_front();
        }
        self.items.push_back(crumb);
    }
    pub fn record(&mut self, category: impl Into<String>, message: impl Into<String>) {
        self.push(Breadcrumb::new(category, message));
    }
    /// Chronological snapshot, oldest first.
    pub fn snapshot(&self) -> Vec<Breadcrumb> {
        self.items.iter().cloned().collect()
    }
    pub fn clear(&mut self) {
        self.items.clear();
    }
}

impl Default for BreadcrumbRing {
    fn default() -> Self {
        Self::new(100)
    }
}
